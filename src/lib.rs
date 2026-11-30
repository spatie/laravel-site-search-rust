#![doc = include_str!("../README.md")]

mod config;
mod index;

pub use config::SearchConfig;
pub use index::{Hit, SiteSearch};
pub use spatie_crawler::{CrawlerBuilder, FinishReason};

/// A crawl, configuration, or persistence failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid URL, selector, glob, header name, or index name.
    #[error("invalid search configuration: {0}")]
    Configuration(String),
    /// The crawler could not be configured or started.
    #[error(transparent)]
    Crawler(#[from] spatie_crawler::Error),
    /// A database operation failed.
    #[error("database operation failed: {0}")]
    Database(laravel::Error),
    /// An incomplete crawl never replaces the searchable index.
    #[error("crawl incomplete ({reason:?}): {failed} failed URLs; {message}")]
    IncompleteCrawl {
        /// Crawler stop reason.
        reason: FinishReason,
        /// Number of failed requests.
        failed: usize,
        /// Crawler diagnostic, when available.
        message: String,
    },
}

/// Result type for site-search operations.
pub type Result<T> = std::result::Result<T, Error>;

impl From<laravel::Error> for Error {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

#[cfg(doctest)]
mod guide {
    include!(concat!(env!("OUT_DIR"), "/documentation.rs"));
}
