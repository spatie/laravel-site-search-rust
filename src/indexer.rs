//! Page extraction and application-defined indexers.

use std::collections::HashSet;

use scraper::{ElementRef, Html};
use serde::{Deserialize, Serialize};
use spatie_crawler::Page;

use crate::{Result, SearchConfig};

/// Text beneath a heading, with an optional deep-link anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Searchable text.
    pub text: String,
    /// The most recent heading's ID; an unlabelled heading resets it.
    pub anchor: Option<String>,
}

/// A page supplied to a search driver. Applications may change every field.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Canonical page URL.
    pub url: String,
    /// HTML title, with configured suffixes removed.
    pub title: String,
    /// First level-one heading.
    pub h1: Option<String>,
    /// Meta description.
    pub description: Option<String>,
    /// Searchable body text.
    pub content: String,
    /// Individual entries with heading anchors.
    pub entries: Vec<Entry>,
    /// Last modification time, as Unix seconds.
    pub date_modified_timestamp: Option<i64>,
    /// Application-defined indexed properties.
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Convert a crawled response into an indexed document, or skip it.
pub trait Indexer: Send + Sync + std::fmt::Debug + 'static {
    /// Extract content. Returning `None` skips indexing without stopping discovery.
    ///
    /// # Errors
    /// Return an error to stop the crawl without replacing the index.
    fn document(&self, page: &Page, config: &SearchConfig) -> Result<Option<Document>>;
}

/// Extract titles, descriptions, headings, anchors and cleaned body text.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultIndexer;

impl Indexer for DefaultIndexer {
    fn document(&self, page: &Page, config: &SearchConfig) -> Result<Option<Document>> {
        self.html(page.final_url.as_str(), &page.text(), config)
            .map(Some)
    }
}

impl DefaultIndexer {
    /// Extract HTML directly, useful for previews and deterministic tests.
    ///
    /// # Errors
    /// Returns [`crate::Error::Url`] if the document URL cannot be parsed.
    pub fn html(&self, url: &str, html: &str, config: &SearchConfig) -> Result<Document> {
        let mut url = url::Url::parse(url)?;
        url.set_fragment(None);
        // Preserve duplicate-key ordering while normalizing distinct query keys.
        let mut pairs: Vec<_> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        pairs.sort_by(|(a, _), (b, _)| a.cmp(b));
        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        let dom = Html::parse_document(html);
        let ignored: HashSet<_> = config
            .selectors
            .iter()
            .flat_map(|selector| dom.select(selector).map(|element| element.id()))
            .collect();
        let visible = |node: ego_tree::NodeRef<'_, scraper::Node>| {
            !ignored.contains(&node.id())
                && !node
                    .ancestors()
                    .any(|ancestor| ignored.contains(&ancestor.id()))
        };
        let text = |element: ElementRef<'_>| {
            normalize(
                &element
                    .descendants()
                    .filter(|node| visible(*node))
                    .filter_map(|node| node.value().as_text().map(|text| text.text.as_ref()))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        let first = |tag: &str| {
            dom.root_element()
                .descendants()
                .filter_map(ElementRef::wrap)
                .find(|element| element.value().name() == tag && visible(**element))
        };
        let mut title = first("title").map_or_else(String::new, text);
        for suffix in &config.title_suffixes {
            if let Some(clean) = title.strip_suffix(suffix) {
                title = clean.trim().into();
            }
        }
        let description = dom
            .root_element()
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|element| {
                element.value().name() == "meta" && element.attr("name") == Some("description")
            })
            .and_then(|element| element.attr("content"))
            .map(normalize);
        let body = first("body");
        let mut entries = Vec::new();
        let mut anchor = None;
        if let Some(body) = body {
            for node in body.descendants().filter(|node| visible(*node)) {
                if let Some(element) = ElementRef::wrap(node)
                    && matches!(
                        element.value().name(),
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    )
                {
                    anchor = element
                        .attr("id")
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned);
                }
                if let Some(text) = node.value().as_text() {
                    for line in text.lines().map(normalize).filter(|line| line.len() > 3) {
                        let bytes = line.as_bytes();
                        let path = matches!(bytes[0], b'.' | b'/')
                            && (bytes[1].is_ascii_alphanumeric() || b"_./\\-".contains(&bytes[1]));
                        if !line.starts_with("{\"") && !path {
                            entries.push(Entry {
                                text: line,
                                anchor: anchor.clone(),
                            });
                        }
                    }
                }
            }
        }
        Ok(Document {
            url: url.into(),
            title,
            h1: first("h1").map(text),
            description,
            content: body.map_or_else(String::new, text),
            entries,
            date_modified_timestamp: None,
            extra: Default::default(),
        })
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
