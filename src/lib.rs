#![doc = include_str!("../README.md")]

pub mod commands;
mod config;
pub mod drivers;
mod error;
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
pub use error::{Error, Result};
pub use index::{CrawlReport, SiteSearch};
pub use indexer::{DefaultIndexer, Document, Entry, Indexer};
pub use manager::{Profiles, SearchManager};
pub use provider::{service_provider, service_provider_with_job};
pub use results::{Hit, SearchResults};
pub use settings::Config;
pub use spatie_crawler::{CrawlerBuilder, FinishReason};

#[cfg(doctest)]
mod guide {
    include!(concat!(env!("OUT_DIR"), "/documentation.rs"));
}
