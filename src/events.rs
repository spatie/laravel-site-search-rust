//! Native events dispatched by managed and explicitly event-enabled crawls.

/// Index refresh is starting; the current index remains searchable.
#[derive(Clone, Debug)]
pub struct IndexingStarted {
    /// Logical index name.
    pub index: String,
}
/// A response was extracted into the pending refresh.
#[derive(Clone, Debug)]
pub struct IndexedUrl {
    /// Logical index name.
    pub index: String,
    /// Extracted URL, including custom indexer changes.
    pub url: String,
    /// Original response, discovery source, headers and transfer statistics.
    pub page: std::sync::Arc<spatie_crawler::Page>,
    /// Progress at the time of extraction.
    pub progress: spatie_crawler::Progress,
}
/// A URL failed; the refresh will not replace the current index.
#[derive(Clone, Debug)]
pub struct FailedToCrawlUrl {
    /// Logical index name.
    pub index: String,
    /// Failed URL.
    pub url: String,
    /// Crawler diagnostic.
    pub error: String,
    /// Page that linked to the failed URL, when known.
    pub found_on: Option<url::Url>,
    /// Progress at the time of failure.
    pub progress: spatie_crawler::Progress,
}
/// Crawling has stopped, before storage is replaced.
#[derive(Clone, Debug)]
pub struct CrawlFinished {
    /// Logical index name.
    pub index: String,
    /// Why the crawler stopped.
    pub reason: spatie_crawler::FinishReason,
    /// Number of distinct staged pages.
    pub indexed: usize,
    /// Number of failed requests.
    pub failed: usize,
    /// Final discovery, request and timing counters.
    pub progress: spatie_crawler::Progress,
}
/// The new index contents were committed. Unlike a pending staging index,
/// listeners can immediately query this logical name.
#[derive(Clone, Debug)]
pub struct NewIndexCreated {
    /// Searchable logical index name.
    pub index: String,
}
/// A complete refresh was committed successfully.
#[derive(Clone, Debug)]
pub struct IndexingEnded {
    /// Logical index name.
    pub index: String,
    /// Number of searchable pages.
    pub indexed: usize,
}
