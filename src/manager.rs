//! Saved-index orchestration using native container, models, events and locks.
use crate::{
    Config, Error, Result, SearchResults, SiteSearch,
    drivers::{ArrayDriver, DatabaseDriver, Driver, MeiliSearchDriver},
    models::SiteSearchConfig,
    profiles::{DefaultSearchProfile, SearchProfile},
};
use laravel::{db::DatabaseManager, model::update, time::Timestamp};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

/// Named profiles selected by saved indexes. Replace this native container
/// binding to supply application indexers and crawler options.
#[derive(Clone)]
pub struct Profiles(BTreeMap<String, Arc<dyn SearchProfile>>);

impl Default for Profiles {
    fn default() -> Self {
        let mut profiles = Self(BTreeMap::new());
        profiles.add("default", DefaultSearchProfile);
        profiles
    }
}
impl std::fmt::Debug for Profiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.0.keys()).finish()
    }
}
impl Profiles {
    /// Register a profile; the same name replaces a previous registration.
    pub fn add(&mut self, name: impl Into<String>, profile: impl SearchProfile) -> &mut Self {
        self.0.insert(name.into(), Arc::new(profile));
        self
    }
}

/// Container service used by commands and crawl jobs.
#[derive(Debug)]
pub struct SearchManager {
    config: Config,
    profiles: Arc<Profiles>,
    databases: Arc<DatabaseManager>,
    array: ArrayDriver,
}

impl SearchManager {
    /// Construct with application-owned framework services.
    pub fn new(config: Config, profiles: Arc<Profiles>, databases: Arc<DatabaseManager>) -> Self {
        Self {
            config,
            profiles,
            databases,
            array: ArrayDriver::default(),
        }
    }

    /// Refresh a saved index. A native cache lock serializes concurrent jobs.
    /// Use a shared cache store when workers run in different processes.
    ///
    /// # Errors
    /// Returns [`Error::AlreadyCrawling`] if the lock is held. Otherwise propagates
    /// saved configuration, crawl, backend and framework failures without erasing their types.
    pub async fn crawl(&self, id: i64) -> Result<usize> {
        let lock = laravel::cache::lock(
            &format!("site-search:crawl:{id}"),
            Duration::from_secs(3600),
        )?;
        lock.get(|| async { Ok(self.crawl_locked(id).await) })
            .await?
            .ok_or(Error::AlreadyCrawling(id))?
    }

    async fn crawl_locked(&self, id: i64) -> Result<usize> {
        let mut model = SiteSearchConfig::find_or_fail(id).await?;
        let search = self.index(&model)?;
        let rules = self.config.crawl_config(&model.crawl_url)?;
        update!(model {
            crawling_started_at: Some(Timestamp::now()),
            crawling_ended_at: None::<Timestamp>,
            finish_reason: None::<String>
        })
        .await?;
        let result = search.crawl_with_events(rules, |crawler| crawler).await;
        let reason = match &result {
            Ok(_) => "completed".to_owned(),
            Err(error) => error.to_string(),
        };
        update!(model {
            crawling_ended_at: Some(Timestamp::now()),
            finish_reason: Some(reason)
        })
        .await?;
        if let Ok(report) = &result {
            update!(model {
                number_of_urls_indexed: report.indexed as i64,
                urls_found: report.progress.discovered as i64,
                urls_failed: report.progress.failed as i64
            })
            .await?;
        } else if let Err(Error::IncompleteCrawl {
            discovered, failed, ..
        }) = &result
        {
            update!(model {
                urls_found: *discovered as i64,
                urls_failed: *failed as i64
            })
            .await?;
        }
        result.map(|report| report.indexed)
    }

    /// Resolve a saved name, driver, connection and profile, then search it.
    ///
    /// # Errors
    /// Returns an error if the saved index is missing, its configuration is invalid,
    /// or the selected driver cannot execute the query.
    pub async fn search(
        &self,
        name: &str,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &Map<String, Value>,
    ) -> Result<SearchResults> {
        let model = SiteSearchConfig::query()
            .filter(SiteSearchConfig::name.eq(name))
            .first_or_fail()
            .await?;
        self.index(&model)?
            .search(query, limit, offset, parameters)
            .await
    }

    fn index(
        &self,
        model: &SiteSearchConfig,
    ) -> Result<SiteSearch<Backend, Arc<dyn SearchProfile>>> {
        let extra: Value = serde_json::from_str(&model.extra)?;
        let profile_name = model
            .profile
            .as_ref()
            .unwrap_or(&self.config.default_profile);
        let profile = self
            .profiles
            .0
            .get(profile_name)
            .ok_or_else(|| Error::UnknownProfile(profile_name.clone()))?;
        let driver = match model
            .driver
            .as_deref()
            .unwrap_or(&self.config.default_driver)
        {
            "database" => {
                let connection = if let Some(name) = extra["database"]["connection"].as_str() {
                    self.databases.connection(name)?
                } else {
                    self.databases.default_connection()?
                };
                let driver = DatabaseDriver::new(connection);
                Backend::Database(if extra["database"]["fullText"].as_bool() == Some(true) {
                    driver.full_text()
                } else {
                    driver
                })
            }
            "array" => Backend::Array(self.array.clone()),
            "meilisearch" => Backend::MeiliSearch(Box::new(MeiliSearchDriver::new(
                extra["meilisearch"]["url"]
                    .as_str()
                    .unwrap_or("http://127.0.0.1:7700"),
                extra["meilisearch"]["apiKey"].as_str().map(str::to_owned),
                extra["meilisearch"]
                    .get("indexSettings")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({})),
            )?)),
            driver => {
                return Err(Error::UnknownDriver(driver.to_owned()));
            }
        };
        Ok(SiteSearch::with_driver(driver, &model.name)?
            .profile(Arc::clone(profile))
            .indexer(Arc::clone(&self.config.default_indexer)))
    }
}

#[derive(Debug)]
enum Backend {
    Database(DatabaseDriver),
    Array(ArrayDriver),
    MeiliSearch(Box<MeiliSearchDriver>),
}

impl Driver for Backend {
    async fn replace(&self, name: &str, hits: &[crate::Hit]) -> Result<()> {
        match self {
            Self::Database(d) => d.replace(name, hits).await,
            Self::Array(d) => d.replace(name, hits).await,
            Self::MeiliSearch(d) => d.replace(name, hits).await,
        }
    }
    async fn search(
        &self,
        name: &str,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &Map<String, Value>,
    ) -> Result<SearchResults> {
        match self {
            Self::Database(d) => d.search(name, query, limit, offset, parameters).await,
            Self::Array(d) => d.search(name, query, limit, offset, parameters).await,
            Self::MeiliSearch(d) => d.search(name, query, limit, offset, parameters).await,
        }
    }
    async fn delete_index(&self, name: &str) -> Result<()> {
        match self {
            Self::Database(d) => d.delete_index(name).await,
            Self::Array(d) => d.delete_index(name).await,
            Self::MeiliSearch(d) => d.delete_index(name).await,
        }
    }
    async fn all_index_names(&self) -> Result<Vec<String>> {
        match self {
            Self::Database(d) => d.all_index_names().await,
            Self::Array(d) => d.all_index_names().await,
            Self::MeiliSearch(d) => d.all_index_names().await,
        }
    }
    async fn document_count(&self, name: &str) -> Result<usize> {
        match self {
            Self::Database(d) => d.document_count(name).await,
            Self::Array(d) => d.document_count(name).await,
            Self::MeiliSearch(d) => d.document_count(name).await,
        }
    }
    async fn is_processing(&self, name: &str) -> Result<bool> {
        match self {
            Self::Database(d) => d.is_processing(name).await,
            Self::Array(d) => d.is_processing(name).await,
            Self::MeiliSearch(d) => d.is_processing(name).await,
        }
    }
}
