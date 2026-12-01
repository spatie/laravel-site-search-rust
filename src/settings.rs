//! Typed configuration defaults and environment values.
use crate::{Result, SearchConfig};
use laravel::config::Env;

/// Global defaults. Per-index options live on the saved model.
#[derive(Clone, Debug)]
pub struct Config {
    /// Register `site-search:crawl`. Disable when the application owns that command.
    pub register_crawl_command: bool,
    /// Backend used when a model does not select one.
    pub default_driver: String,
    /// Name in the native `Profiles` binding.
    pub default_profile: String,
    /// Default extraction strategy; profiles can replace it for individual pages.
    pub default_indexer: std::sync::Arc<dyn crate::Indexer>,
    /// Paths whose links are followed but content is not indexed.
    pub ignore_content_on_urls: Vec<String>,
    /// Paths never requested.
    pub do_not_crawl_urls: Vec<String>,
    /// Subtrees removed before extraction.
    pub ignore_content_by_css_selector: Vec<String>,
    /// Presence of any header suppresses indexing.
    pub do_not_index_content_headers: Vec<String>,
    /// Optional native queue connection for dispatched crawl jobs.
    pub queue_connection: Option<String>,
    /// Optional native queue name for dispatched crawl jobs.
    pub queue: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            register_crawl_command: true,
            default_driver: "database".into(),
            default_profile: "default".into(),
            default_indexer: std::sync::Arc::new(crate::DefaultIndexer),
            ignore_content_on_urls: Vec::new(),
            do_not_crawl_urls: Vec::new(),
            ignore_content_by_css_selector: Vec::new(),
            do_not_index_content_headers: Vec::new(),
            queue_connection: None,
            queue: None,
        }
    }
}

impl Config {
    /// Read driver, profile and queue defaults from `SITE_SEARCH_*` variables.
    pub fn from_env(env: &Env) -> Self {
        Self {
            default_driver: env
                .get("SITE_SEARCH_DRIVER")
                .unwrap_or_else(|| "database".into()),
            default_profile: env
                .get("SITE_SEARCH_PROFILE")
                .unwrap_or_else(|| "default".into()),
            queue_connection: env.get("SITE_SEARCH_QUEUE_CONNECTION"),
            queue: env.get("SITE_SEARCH_QUEUE"),
            ..Self::default()
        }
    }
    pub(crate) fn crawl_config(&self, url: &str) -> Result<SearchConfig> {
        SearchConfig::new(url)?
            .ignore_urls(&self.ignore_content_on_urls)?
            .do_not_crawl(&self.do_not_crawl_urls)?
            .ignore_selectors(&self.ignore_content_by_css_selector)?
            .no_index_headers(&self.do_not_index_content_headers)
    }
}
