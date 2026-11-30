use super::Driver;
use crate::{Error, Hit, Result, SearchResults};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;
use url::Url;

/// Meilisearch HTTP backend with task completion and atomic index swaps.
#[derive(Clone)]
pub struct MeiliSearchDriver {
    client: reqwest::Client,
    url: Url,
    key: Option<String>,
    settings: Map<String, Value>,
}

impl std::fmt::Debug for MeiliSearchDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeiliSearchDriver").finish_non_exhaustive()
    }
}

impl MeiliSearchDriver {
    /// Use an explicit endpoint, optional API key and index settings.
    pub fn new(url: &str, key: Option<String>, settings: Value) -> Result<Self> {
        let url = Url::parse(url).map_err(|e| Error::Configuration(e.to_string()))?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Configuration(
                "expected an HTTP(S) Meilisearch endpoint without credentials, query or fragment"
                    .into(),
            ));
        }
        let settings = settings
            .as_object()
            .cloned()
            .ok_or_else(|| Error::Configuration("Meilisearch settings must be an object".into()))?;
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?,
            url,
            key,
            settings,
        })
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<reqwest::Response> {
        let mut url = self.url.clone();
        let (path, query) = path
            .split_once('?')
            .map_or((path, None), |(path, query)| (path, Some(query)));
        url.set_path(&format!(
            "{}/{}",
            self.url.path().trim_end_matches('/'),
            path
        ));
        url.set_query(query);
        let mut request = self.client.request(method, url);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        Ok(request.send().await?)
    }

    async fn task(&self, method: Method, path: &str, body: Option<Value>) -> Result<()> {
        #[derive(Deserialize)]
        struct Task {
            #[serde(rename = "taskUid")]
            task_uid: u64,
        }
        let task: Task = self
            .request(method, path, body)
            .await?
            .error_for_status()?
            .json()
            .await?;
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let status: Value = self
                    .request(Method::GET, &format!("tasks/{}", task.task_uid), None)
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                match status["status"].as_str() {
                    Some("succeeded") => return Ok(()),
                    Some("failed" | "canceled") => {
                        return Err(Error::Backend(format!(
                            "Meilisearch task {} {}",
                            task.task_uid, status["status"]
                        )));
                    }
                    _ => tokio::time::sleep(Duration::from_millis(25)).await,
                }
            }
        })
        .await
        .map_err(|_| Error::Backend("Meilisearch task timed out".into()))?
    }
}

impl Driver for MeiliSearchDriver {
    async fn replace(&self, index: &str, documents: &[Hit]) -> Result<()> {
        crate::index::validate_name(index)?;
        let staging = format!("site_search_{}", uuid::Uuid::new_v4().simple());
        let result = async {
            self.task(
                Method::POST,
                "indexes",
                Some(json!({"uid": staging, "primaryKey": "id"})),
            )
            .await?;
            let mut settings = self.settings.clone();
            settings.entry("searchableAttributes").or_insert_with(|| {
                json!(["content", "title", "h1", "description", "url", "extra"])
            });
            self.task(
                Method::PATCH,
                &format!("indexes/{staging}/settings"),
                Some(Value::Object(settings)),
            )
            .await?;
            for batch in documents.chunks(1000) {
                self.task(
                    Method::POST,
                    &format!("indexes/{staging}/documents"),
                    Some(serde_json::to_value(batch)?),
                )
                .await?;
            }
            let response = self
                .request(Method::GET, &format!("indexes/{index}"), None)
                .await?;
            if response.status() == StatusCode::NOT_FOUND {
                self.task(
                    Method::POST,
                    "indexes",
                    Some(json!({"uid": index, "primaryKey": "id"})),
                )
                .await?;
            } else {
                response.error_for_status()?;
            }
            self.task(
                Method::POST,
                "swap-indexes",
                Some(json!([{"indexes": [index, staging]}])),
            )
            .await
        }
        .await;
        // The staging name contains the former index after a successful swap.
        if let Err(error) = self.delete_index(&staging).await {
            tracing::warn!(index = staging, %error, "Could not remove staging search index");
        }
        result?;
        Ok(())
    }

    async fn search(
        &self,
        index: &str,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &Map<String, Value>,
    ) -> Result<SearchResults> {
        crate::index::validate_name(index)?;
        let mut body = parameters.clone();
        body.insert("q".into(), json!(query));
        body.insert("limit".into(), json!(limit));
        body.insert("offset".into(), json!(offset));
        #[derive(Deserialize)]
        struct Response {
            hits: Vec<Hit>,
            #[serde(rename = "estimatedTotalHits")]
            total: usize,
        }
        let result: Response = self
            .request(
                Method::POST,
                &format!("indexes/{index}/search"),
                Some(Value::Object(body)),
            )
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(SearchResults {
            hits: result.hits,
            total_count: result.total,
            limit,
            offset,
        })
    }
    async fn delete_index(&self, index: &str) -> Result<()> {
        crate::index::validate_name(index)?;
        let response = self
            .request(Method::GET, &format!("indexes/{index}"), None)
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(());
        }
        response.error_for_status()?;
        self.task(Method::DELETE, &format!("indexes/{index}"), None)
            .await
    }
    async fn all_index_names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        loop {
            #[derive(Deserialize)]
            struct Index {
                uid: String,
            }
            #[derive(Deserialize)]
            struct Listing {
                results: Vec<Index>,
                total: usize,
            }
            let value: Listing = self
                .request(
                    Method::GET,
                    &format!("indexes?offset={}&limit=100", names.len()),
                    None,
                )
                .await?
                .error_for_status()?
                .json()
                .await?;
            let empty = value.results.is_empty();
            names.extend(value.results.into_iter().map(|index| index.uid));
            if empty || names.len() >= value.total {
                break;
            }
        }
        Ok(names)
    }
    async fn document_count(&self, index: &str) -> Result<usize> {
        crate::index::validate_name(index)?;
        let value: Value = self
            .request(Method::GET, &format!("indexes/{index}/stats"), None)
            .await?
            .error_for_status()?
            .json()
            .await?;
        value["numberOfDocuments"]
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| Error::Backend("invalid Meilisearch stats response".into()))
    }
    async fn is_processing(&self, index: &str) -> Result<bool> {
        crate::index::validate_name(index)?;
        let value: Value = self
            .request(Method::GET, &format!("indexes/{index}/stats"), None)
            .await?
            .error_for_status()?
            .json()
            .await?;
        value["isIndexing"]
            .as_bool()
            .ok_or_else(|| Error::Backend("invalid Meilisearch stats response".into()))
    }
}
