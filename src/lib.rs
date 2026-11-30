#![doc = include_str!("../README.md")]

pub mod commands;
mod config;
pub mod drivers;
pub mod events;
mod index;
mod indexer;
pub mod jobs;
mod manager;
pub mod models;
pub mod profiles;
mod provider;
mod results;
mod settings;

pub use config::SearchConfig;
pub use index::{CrawlReport, Hit, SearchResults, SiteSearch};
pub use indexer::{DefaultIndexer, Document, Entry, Indexer};
pub use manager::{Profiles, SearchManager};
pub use provider::{service_provider, service_provider_with_job};
pub use settings::Config;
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
    /// A document could not be encoded or decoded.
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    /// The remote search service could not be reached.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// A remote search task failed or returned an invalid response.
    #[error("search backend failed: {0}")]
    Backend(String),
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
        Self::Database(error)
    }
}

#[cfg(doctest)]
mod guide {
    include!(concat!(env!("OUT_DIR"), "/documentation.rs"));
}
