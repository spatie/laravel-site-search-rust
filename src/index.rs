use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

use laravel::db::{self, AnyConnection};
use scraper::{ElementRef, Html};
use serde::Serialize;
use sha2::{Digest, Sha256};
use spatie_crawler::{CrawlEvent, Crawler, CrawlerBuilder, FinishReason, Page};

use crate::{Error, Result, SearchConfig};

/// A ranked page hit. IDs are stable SHA-256 keys, not application model IDs.
#[derive(Clone, Debug, PartialEq, Serialize, db::FromRow)]
pub struct Hit {
    /// Stable key derived from the index name and canonical URL.
    pub id: String,
    /// Absolute final URL, with its query preserved and fragment removed.
    pub url: String,
    /// Cleaned HTML title.
    pub title: String,
    /// Searchable body text, without ignored selector subtrees.
    pub content: String,
    /// Sum of matched token weights; higher values rank first.
    pub score: f64,
}

/// Persistent rendered-page search over a real framework connection.
#[derive(Clone, Debug)]
pub struct SiteSearch {
    connection: AnyConnection,
    name: String,
}

impl SiteSearch {
    /// Select a named index. Names contain 1–100 ASCII letters, digits, `_` or `-`.
    pub fn new(connection: AnyConnection, index_name: &str) -> Result<Self> {
        if index_name.is_empty()
            || index_name.len() > 100
            || !index_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(Error::Configuration(
                "index name must contain 1–100 ASCII letters, digits, underscores or hyphens"
                    .into(),
            ));
        }
        Ok(Self {
            connection,
            name: index_name.into(),
        })
    }

    /// Create the shared page and inverted-token tables if absent.
    /// Call during application setup, not on each search request.
    pub async fn migrate(&self) -> Result<()> {
        if matches!(
            self.connection.driver(),
            db::Driver::MySql | db::Driver::MariaDb
        ) {
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_pages (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, url LONGTEXT NOT NULL, title LONGTEXT NOT NULL, content LONGTEXT NOT NULL, KEY site_search_index_name (index_name)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_terms (term VARCHAR(64) NOT NULL, page_id VARCHAR(64) NOT NULL, score DOUBLE PRECISION NOT NULL, PRIMARY KEY (term, page_id), KEY site_search_page_id (page_id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin").statement().await?;
        } else {
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_pages (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL)").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_terms (term VARCHAR(64) NOT NULL, page_id VARCHAR(64) NOT NULL, score DOUBLE PRECISION NOT NULL, PRIMARY KEY (term, page_id))").statement().await?;
            self.connection.query("CREATE INDEX IF NOT EXISTS site_search_index_name ON site_search_pages (index_name)").statement().await?;
            self.connection
                .query(
                    "CREATE INDEX IF NOT EXISTS site_search_page_id ON site_search_terms (page_id)",
                )
                .statement()
                .await?;
        }
        Ok(())
    }

    /// Crawl rendered HTML and atomically replace this index after a complete,
    /// failure-free crawl. The callback configures the published crawler.
    /// Same-origin/subtree and do-not-crawl rules are applied after the callback.
    ///
    /// Defaults: 10,000 requests, 30 minutes, one worker, 100ms delay, robots on.
    /// A page/time limit or failed URL returns an error without changing the index.
    /// Pages are staged in memory until the crawl finishes. Run one crawl per index
    /// at a time. This method never creates tables implicitly.
    pub async fn crawl(
        &self,
        config: SearchConfig,
        configure: impl FnOnce(CrawlerBuilder) -> CrawlerBuilder,
    ) -> Result<usize> {
        let rules = config.clone();
        let crawler = configure(
            Crawler::builder(config.base.as_str())?
                .concurrency(1)
                .delay(Duration::from_millis(100))
                .max_pages(10_000)
                .time_limit(Duration::from_secs(1800))
                .discover_sitemaps(false),
        )
        .allow_external_links(false)
        .include_subdomains(false)
        .match_www(false)
        .allowed_mime_types(["text/html", "application/xhtml+xml"])
        .should_crawl(move |url| rules.should_crawl(url))
        .build()?;
        let mut crawl = crawler.crawl();
        let mut pages = BTreeMap::new();
        let mut failed = 0;
        let mut finish = FinishReason::Failed;
        let mut message = String::new();
        while let Some(event) = crawl.next().await {
            match event {
                CrawlEvent::Page { page, .. } => {
                    if let Some(hit) = self.extract(&page, &config) {
                        pages.insert(hit.id.clone(), hit);
                    }
                }
                CrawlEvent::Failed { error, .. } => {
                    failed += 1;
                    message = error;
                }
                CrawlEvent::Finished { reason, error, .. } => {
                    finish = reason;
                    if let Some(error) = error {
                        message = error;
                    }
                }
                _ => {}
            }
        }
        if finish != FinishReason::Completed || failed > 0 {
            return Err(Error::IncompleteCrawl {
                reason: finish,
                failed,
                message,
            });
        }
        self.replace(&pages).await?;
        Ok(pages.len())
    }

    /// Return at most `limit` hits containing every distinct query token.
    /// Unicode alphanumeric tokens are lowercased; punctuation is a separator,
    /// never query syntax. Empty queries and zero limits return no hits. At most
    /// 32 distinct tokens are accepted. Title occurrences weigh 8, body occurrences
    /// weigh 1 (each capped at 10 occurrences per token). Ties sort by URL.
    /// No stemming, prefix matching, stop-word removal, or model lookup occurs.
    pub async fn query(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        let terms: Vec<_> = tokens(query).into_iter().collect();
        if terms.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        if terms.len() > 32 {
            return Err(Error::Configuration(
                "search accepts at most 32 distinct tokens".into(),
            ));
        }
        let count = terms.len() as i64;
        let terms: Vec<_> = terms
            .iter()
            .map(|term| format!("{:x}", Sha256::digest(term)))
            .collect();
        let limit = i64::try_from(limit).map_err(|e| Error::Configuration(e.to_string()))?;
        let name = &self.name;
        let connection = &self.connection;
        Ok(db::query!(connection,
            "SELECT p.id, p.url, p.title, p.content, matched.score FROM site_search_pages p JOIN (SELECT page_id, SUM(score) AS score FROM site_search_terms WHERE term IN ({...terms}) GROUP BY page_id HAVING COUNT(*) = {count}) matched ON p.id = matched.page_id WHERE p.index_name = {name} ORDER BY matched.score DESC, p.url ASC LIMIT {limit}"
        ).select_as::<Hit>().await?)
    }

    fn extract(&self, page: &Page, config: &SearchConfig) -> Option<Hit> {
        if page.status != 200
            || !page.document.may_index
            || !config.should_index(&page.url)
            || !config.should_index(&page.final_url)
            || config
                .headers
                .iter()
                .any(|h| page.headers.contains_key(h.as_str()))
        {
            return None;
        }
        let mut url = page.final_url.clone();
        url.set_fragment(None);
        // Keep repeated values in their original order: servers may use the first
        // or last value. Different keys can be sorted without that ambiguity.
        let mut pairs: Vec<_> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        pairs.sort_by(|(left, _), (right, _)| left.cmp(right));
        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        let dom = Html::parse_document(&page.text());
        let ignored: HashSet<_> = config
            .selectors
            .iter()
            .flat_map(|s| dom.select(s).map(|e| e.id()))
            .collect();
        let text = |element: ElementRef<'_>| {
            element
                .descendants()
                .filter_map(|node| {
                    let text = node.value().as_text()?;
                    (!node
                        .ancestors()
                        .any(|ancestor| ignored.contains(&ancestor.id())))
                    .then_some(text.text.as_ref())
                })
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut title = dom
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|e| e.value().name() == "title")
            .map(text)
            .unwrap_or_default();
        for suffix in &config.title_suffixes {
            if let Some(clean) = title.strip_suffix(suffix) {
                title = clean.trim().into();
            }
        }
        let body = dom
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|e| e.value().name() == "body")?;
        let content = text(body);
        let id = format!("{:x}", Sha256::digest(format!("{}\0{url}", self.name)));
        Some(Hit {
            id,
            url: url.into(),
            title,
            content,
            score: 0.0,
        })
    }

    async fn replace(&self, pages: &BTreeMap<String, Hit>) -> Result<()> {
        let name = &self.name;
        self.connection.transaction_with_attempts(3, async |tx| {
        db::query!(tx, "DELETE FROM site_search_terms WHERE page_id IN (SELECT id FROM site_search_pages WHERE index_name = {name})").delete().await?;
        db::query!(
            tx,
            "DELETE FROM site_search_pages WHERE index_name = {name}"
        )
        .delete()
        .await?;
        for page in pages.values() {
            db::query!(tx, "INSERT INTO site_search_pages (id, index_name, url, title, content) VALUES ({page.id}, {name}, {page.url}, {page.title}, {page.content})").insert().await?;
            let mut weights = BTreeMap::<String, f64>::new();
            for (text, weight) in [(&page.title, 8.0), (&page.content, 1.0)] {
                let mut occurrences = BTreeMap::<String, usize>::new();
                for token in split_tokens(text) {
                    *occurrences.entry(token).or_default() += 1;
                }
                for (term, count) in occurrences {
                    *weights.entry(term).or_default() += count.min(10) as f64 * weight;
                }
            }
            // Hashing tokens keeps exact Unicode matching independent of the
            // database's default (possibly accent-insensitive) collation.
            let rows: Vec<_> = weights.into_iter().map(|(term, score)| {
                (format!("{:x}", Sha256::digest(term)), &page.id, score)
            }).collect();
            for batch in rows.chunks(250) {
                db::query!(tx, "INSERT INTO site_search_terms (term, page_id, score) VALUES {...batch(0, 1, 2)}").insert().await?;
            }
        }
        Ok(())
        }).await?;
        Ok(())
    }
}

fn split_tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
}

fn tokens(text: &str) -> BTreeSet<String> {
    split_tokens(text).collect()
}
