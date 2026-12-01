use spatie_crawler::FinishReason;

/// A crawl, configuration, framework or backend failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A URL could not be parsed.
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    /// The crawl URL has an unsupported scheme, no host or embedded credentials.
    #[error("expected an HTTP(S) site URL without credentials")]
    InvalidSiteUrl,
    /// The Meilisearch endpoint contains unsupported URL components.
    #[error("expected an HTTP(S) Meilisearch endpoint without credentials, query or fragment")]
    InvalidEndpoint,
    /// A path exclusion is not a valid glob.
    #[error("invalid path glob: {0}")]
    Glob(#[from] globset::Error),
    /// A CSS exclusion could not be parsed.
    #[error("invalid CSS selector {selector:?}: {message}")]
    Selector {
        /// The supplied selector.
        selector: String,
        /// Owned diagnostic because scraper's parser error borrows its input.
        message: String,
    },
    /// A response-header exclusion is not a valid HTTP header name.
    #[error("invalid header name: {0}")]
    InvalidHeader(String),
    /// Index names must be 1–100 ASCII letters, digits, underscores or hyphens.
    #[error("index name must contain 1–100 ASCII letters, digits, underscores or hyphens")]
    InvalidIndexName,
    /// A saved index selects an unregistered profile.
    #[error("unknown search profile: {0}")]
    UnknownProfile(String),
    /// A saved index selects an unsupported driver.
    #[error("unknown search driver: {0}")]
    UnknownDriver(String),
    /// Meilisearch index settings must be a JSON object.
    #[error("Meilisearch settings must be an object")]
    InvalidSettings,
    /// Only Meilisearch accepts backend-specific search parameters.
    #[error("this driver does not support search parameters")]
    UnsupportedParameters,
    /// Database and in-memory search accept at most 32 distinct tokens.
    #[error("search accepts at most 32 distinct tokens")]
    TooManyTokens,
    /// A pagination value cannot be represented by the database.
    #[error("pagination value exceeds the database range: {0}")]
    Pagination(#[from] std::num::TryFromIntError),
    /// The crawler could not be configured or started.
    #[error(transparent)]
    Crawler(#[from] spatie_crawler::Error),
    /// A framework service, database operation or event listener failed.
    #[error("framework operation failed: {0}")]
    Framework(laravel::Error),
    /// A document could not be encoded or decoded.
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    /// A remote search request failed or returned an invalid response.
    #[error(transparent)]
    Http(#[from] laravel::http::client::Error),
    /// A Meilisearch write task failed or was canceled.
    #[error("Meilisearch task {id} {status}")]
    TaskFailed {
        /// Remote task ID.
        id: u64,
        /// Remote terminal status.
        status: String,
    },
    /// A Meilisearch write did not complete within the task deadline.
    #[error("Meilisearch task timed out: {0}")]
    TaskTimeout(#[from] tokio::time::error::Elapsed),
    /// Another worker holds the saved index's crawl lock.
    #[error("index {0} is already being crawled")]
    AlreadyCrawling(i64),
    /// An incomplete crawl never replaces the searchable index.
    #[error("crawl incomplete ({reason:?}): {failed} failed URLs; {message}")]
    IncompleteCrawl {
        /// Crawler stop reason.
        reason: FinishReason,
        /// Number of failed requests.
        failed: usize,
        /// Number of discovered URLs at the end of the crawl.
        discovered: usize,
        /// Crawler diagnostic, when available.
        message: String,
    },
}

/// Result type for site-search operations.
pub type Result<T> = std::result::Result<T, Error>;

impl From<laravel::Error> for Error {
    fn from(error: laravel::Error) -> Self {
        Self::Framework(error)
    }
}
