use std::{collections::BTreeMap, sync::Arc, time::Duration};

use laravel::db::AnyConnection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spatie_crawler::{CrawlEvent, Crawler, CrawlerBuilder, FinishReason};

use crate::{
    Document, Error, Result, SearchConfig,
    drivers::{DatabaseDriver, Driver},
    profiles::{DefaultSearchProfile, SearchProfile},
};

/// A ranked page hit. IDs are stable hashes, not application model IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// Stable index/URL key.
    pub id: String,
    /// Extracted page and application metadata.
    #[serde(flatten)]
    pub document: Document,
    /// Higher values rank first.
    pub score: f64,
}

impl std::ops::Deref for Hit {
    type Target = Document;
    fn deref(&self) -> &Self::Target {
        &self.document
    }
}

/// Ranked results and pagination metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchResults {
    /// The selected result window.
    pub hits: Vec<Hit>,
    /// Number of matching pages before pagination.
    pub total_count: usize,
    /// Requested maximum number of hits.
    pub limit: usize,
    /// Requested number of skipped hits.
    pub offset: usize,
}

/// Successful refresh statistics, with the Rust crawler's progress snapshot.
#[derive(Clone, Debug)]
pub struct CrawlReport {
    /// Number of distinct committed pages.
    pub indexed: usize,
    /// Final crawler counters, including discovery and failed requests.
    pub progress: spatie_crawler::Progress,
}

/// Crawl orchestration over an application-selected driver and profile.
#[derive(Clone, Debug)]
pub struct SiteSearch<D = DatabaseDriver, P = DefaultSearchProfile> {
    pub(crate) driver: D,
    pub(crate) name: String,
    profile: Arc<P>,
    indexer: Arc<dyn crate::Indexer>,
}

impl SiteSearch {
    /// Select a persistent database index.
    pub fn new(connection: AnyConnection, name: &str) -> Result<Self> {
        Self::with_driver(DatabaseDriver::new(connection), name)
    }

    /// Create storage during explicit application setup, never during searches.
    pub async fn migrate(&self) -> Result<()> {
        self.driver.migrate().await
    }
}

impl<D: Driver> SiteSearch<D> {
    /// Use an application-owned search backend.
    pub fn with_driver(driver: D, name: &str) -> Result<Self> {
        validate_name(name)?;
        Ok(Self {
            driver,
            name: name.into(),
            profile: Arc::new(DefaultSearchProfile),
            indexer: Arc::new(crate::DefaultIndexer),
        })
    }
}

impl<D: Driver, P: SearchProfile> SiteSearch<D, P> {
    /// Replace the profile, including its crawler and per-page indexer decisions.
    pub fn profile<Q: SearchProfile>(self, profile: Q) -> SiteSearch<D, Q> {
        SiteSearch {
            driver: self.driver,
            name: self.name,
            profile: Arc::new(profile),
            indexer: self.indexer,
        }
    }

    /// Select the default indexer while preserving per-page profile overrides.
    pub fn indexer(mut self, indexer: Arc<dyn crate::Indexer>) -> Self {
        self.indexer = indexer;
        self
    }

    /// Access the selected backend for index administration.
    pub fn driver(&self) -> &D {
        &self.driver
    }

    /// Crawl and replace only after a complete, failure-free crawl. Failed or
    /// capped crawls leave the old index intact. Pages are staged in memory.
    pub async fn crawl(
        &self,
        config: SearchConfig,
        configure: impl FnOnce(CrawlerBuilder) -> CrawlerBuilder,
    ) -> Result<usize> {
        Ok(self.crawl_inner(config, configure, false).await?.indexed)
    }

    /// Crawl within an application and dispatch native lifecycle events.
    /// Event listener failures propagate to the caller.
    pub async fn crawl_with_events(
        &self,
        config: SearchConfig,
        configure: impl FnOnce(CrawlerBuilder) -> CrawlerBuilder,
    ) -> Result<CrawlReport> {
        self.crawl_inner(config, configure, true).await
    }

    async fn crawl_inner(
        &self,
        config: SearchConfig,
        configure: impl FnOnce(CrawlerBuilder) -> CrawlerBuilder,
        events: bool,
    ) -> Result<CrawlReport> {
        if events {
            laravel::event::dispatch(crate::events::IndexingStarted {
                index: self.name.clone(),
            })
            .await?;
        }
        let rules = config.clone();
        let profile = Arc::clone(&self.profile);
        let crawler = configure(
            self.profile.configure_crawler(
                Crawler::builder(config.base.as_str())?
                    .concurrency(1)
                    .delay(Duration::from_millis(100))
                    .max_pages(10_000)
                    .time_limit(Duration::from_secs(1800))
                    .discover_sitemaps(false),
            ),
        )
        .allow_external_links(false)
        .include_subdomains(false)
        .match_www(false)
        .allowed_mime_types(["text/html", "application/xhtml+xml"])
        .should_crawl(move |url| rules.should_crawl(url) && profile.should_crawl(url))
        .build()?;
        let mut crawl = crawler.crawl();
        let mut pages = BTreeMap::new();
        let mut failed = 0;
        let mut finish = FinishReason::Failed;
        let mut progress = spatie_crawler::Progress::default();
        let mut message = String::new();
        while let Some(event) = crawl.next().await {
            match event {
                CrawlEvent::Page { page, progress, .. } => {
                    if page.status != 200
                        || !page.document.may_index
                        || !config.should_index(&page.url)
                        || !config.should_index(&page.final_url)
                        || config
                            .headers
                            .iter()
                            .any(|h| page.headers.contains_key(h.as_str()))
                        || !self.profile.should_index(&page)
                    {
                        continue;
                    }
                    if let Some(document) =
                        self.profile
                            .document(&page, &config, self.indexer.as_ref())?
                    {
                        let id = format!(
                            "{:x}",
                            Sha256::digest(format!("{}\0{}", self.name, document.url))
                        );
                        if events {
                            laravel::event::dispatch(crate::events::IndexedUrl {
                                index: self.name.clone(),
                                url: document.url.clone(),
                                page: Arc::from(page),
                                progress,
                            })
                            .await?;
                        }
                        pages.insert(
                            id.clone(),
                            Hit {
                                id,
                                document,
                                score: 0.0,
                            },
                        );
                    }
                }
                CrawlEvent::Failed {
                    url,
                    error,
                    progress,
                    ..
                } => {
                    failed += 1;
                    if events {
                        laravel::event::dispatch(crate::events::FailedToCrawlUrl {
                            index: self.name.clone(),
                            url: url.url.to_string(),
                            error: error.clone(),
                            found_on: url.found_on,
                            progress,
                        })
                        .await?;
                    }
                    message = error;
                }
                CrawlEvent::Finished {
                    reason,
                    error,
                    progress: final_progress,
                } => {
                    finish = reason;
                    progress = final_progress;
                    if let Some(error) = error {
                        message = error;
                    }
                }
                _ => {}
            }
        }
        if events {
            laravel::event::dispatch(crate::events::CrawlFinished {
                index: self.name.clone(),
                reason: finish,
                indexed: pages.len(),
                failed,
                progress: progress.clone(),
            })
            .await?;
        }
        if finish != FinishReason::Completed || failed > 0 {
            return Err(Error::IncompleteCrawl {
                reason: finish,
                failed,
                message,
                discovered: progress.discovered,
            });
        }
        let hits: Vec<_> = pages.into_values().collect();
        self.driver.replace(&self.name, &hits).await?;
        if events {
            laravel::event::dispatch(crate::events::NewIndexCreated {
                index: self.name.clone(),
            })
            .await?;
            laravel::event::dispatch(crate::events::IndexingEnded {
                index: self.name.clone(),
                indexed: hits.len(),
            })
            .await?;
        }
        Ok(CrawlReport {
            indexed: hits.len(),
            progress,
        })
    }

    /// Search an exact-token ranked result window without backend parameters.
    pub async fn query(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        Ok(self
            .search(query, limit, 0, &serde_json::Map::new())
            .await?
            .hits)
    }

    /// Search with pagination and backend-specific parameters. Database and
    /// in-memory drivers reject unsupported parameters instead of ignoring them.
    pub async fn search(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<SearchResults> {
        self.driver
            .search(&self.name, query, limit, offset, parameters)
            .await
    }
}

pub(crate) fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 100
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(Error::Configuration(
            "index name must contain 1–100 ASCII letters, digits, underscores or hyphens".into(),
        ));
    }
    Ok(())
}
