//! Saved indexes use native models and the application's database connection.
use laravel::{model::model, time::Timestamp};

/// A named site and its latest refresh status.
#[model(table = "site_search_configs")]
pub struct SiteSearchConfig {
    /// Database key passed to queued jobs, which reload the current model.
    pub id: i64,
    /// Unique logical index name.
    pub name: String,
    /// Origin and path subtree to crawl.
    pub crawl_url: String,
    /// Whether the crawl command dispatches this index.
    pub enabled: bool,
    /// Backend name: database, array or meilisearch; absent uses typed config.
    pub driver: Option<String>,
    /// Profile registered in `Profiles`; absent uses typed config.
    pub profile: Option<String>,
    /// JSON object of backend options, including database connection or Meilisearch settings.
    pub extra: String,
    /// Number of URLs committed by the latest successful refresh.
    pub number_of_urls_indexed: i64,
    /// Number of URLs discovered by the latest crawl.
    pub urls_found: i64,
    /// Number of failed URLs in the latest crawl.
    pub urls_failed: i64,
    /// Latest crawl start time.
    pub crawling_started_at: Option<Timestamp>,
    /// Latest crawl end time, including failed crawls.
    pub crawling_ended_at: Option<Timestamp>,
    /// Latest completion or failure diagnostic.
    pub finish_reason: Option<String>,
}

impl SiteSearchConfig {
    /// Validate and persist a new enabled index with default driver and profile.
    ///
    /// # Errors
    /// Returns an error for an invalid index name or crawl URL, or a failed insert.
    pub async fn create_index(name: &str, url: &str) -> crate::Result<Self> {
        crate::index::validate_name(name)?;
        let _ = crate::SearchConfig::new(url)?;
        Ok(laravel::model::create!(SiteSearchConfig {
            name: name,
            crawl_url: url,
            enabled: true,
            driver: None::<String>,
            profile: None::<String>,
            extra: "{}",
            number_of_urls_indexed: 0,
            urls_found: 0,
            urls_failed: 0,
            crawling_started_at: None::<Timestamp>,
            crawling_ended_at: None::<Timestamp>,
            finish_reason: None::<String>,
        })
        .await?)
    }
}
