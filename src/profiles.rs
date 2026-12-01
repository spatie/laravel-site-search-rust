//! Independent crawl, indexing and extraction decisions.
use crate::{Document, Indexer, Result, SearchConfig};
use spatie_crawler::{CrawlerBuilder, Page};
use url::Url;

/// Applications can override only the decisions they need to change.
pub trait SearchProfile: Send + Sync + 'static {
    /// Whether to request a URL, in addition to the configured crawl scope.
    fn should_crawl(&self, _url: &Url) -> bool {
        true
    }
    /// Whether to index a response, without affecting discovery.
    fn should_index(&self, _page: &Page) -> bool {
        true
    }
    /// Choose or call a custom indexer; `None` skips the response.
    ///
    /// # Errors
    /// Propagates indexer failures, stopping the crawl before replacement.
    fn document(
        &self,
        page: &Page,
        config: &SearchConfig,
        indexer: &dyn Indexer,
    ) -> Result<Option<Document>> {
        indexer.document(page, config)
    }
    /// Configure the Rust crawler before mandatory scope restrictions apply.
    fn configure_crawler(&self, crawler: CrawlerBuilder) -> CrawlerBuilder {
        crawler
    }
}

/// Default extraction and configured crawl rules.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultSearchProfile;
impl SearchProfile for DefaultSearchProfile {}

impl<T: SearchProfile + ?Sized> SearchProfile for std::sync::Arc<T> {
    fn should_crawl(&self, url: &Url) -> bool {
        (**self).should_crawl(url)
    }
    fn should_index(&self, page: &Page) -> bool {
        (**self).should_index(page)
    }
    fn document(
        &self,
        page: &Page,
        config: &SearchConfig,
        indexer: &dyn Indexer,
    ) -> Result<Option<Document>> {
        (**self).document(page, config, indexer)
    }
    fn configure_crawler(&self, crawler: CrawlerBuilder) -> CrawlerBuilder {
        (**self).configure_crawler(crawler)
    }
}
