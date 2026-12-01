use super::Driver;
use crate::{Error, Hit, Result, SearchResults};
use laravel::http::{
    Method, StatusCode,
    client::{Client, Response, reqwest},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;
use url::Url;

/// Meilisearch HTTP backend with task completion and atomic index swaps.
/// Send requests inside a Laravel application scope, including standalone callers.
#[derive(Clone)]
pub struct MeiliSearchDriver {
    client: Client,
    url: Url,
    key: Option<String>,
    settings: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    number_of_documents: usize,
    is_indexing: bool,
}

impl std::fmt::Debug for MeiliSearchDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeiliSearchDriver").finish_non_exhaustive()
    }
}

impl MeiliSearchDriver {
    /// Use an explicit endpoint, optional API key and index settings.
    ///
    /// # Errors
    /// Returns URL, endpoint or settings errors for invalid configuration.
    /// Does not contact the server; transport errors are reported when sending requests.
    pub fn new(url: &str, key: Option<String>, settings: Value) -> Result<Self> {
        let url = Url::parse(url)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::InvalidEndpoint);
        }
        let Value::Object(settings) = settings else {
            return Err(Error::InvalidSettings);
        };
        Ok(Self {
            client: Client::new()
                .timeout(Duration::from_secs(30))
                .configure_transport(|transport| {
                    transport
                        .redirect(reqwest::redirect::Policy::none())
                        .retry(reqwest::retry::never())
                }),
            url,
            key,
            settings,
        })
    }

    async fn request(&self, method: Method, path: &str, body: Option<Value>) -> Result<Response> {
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
        let mut request = self.client.request(method, url.as_str());
        if let Some(key) = &self.key {
            request = request.token(key);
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
            .ensure_successful()?
            .json()?;
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let status: Value = self
                    .request(Method::GET, &format!("tasks/{}", task.task_uid), None)
                    .await?
                    .ensure_successful()?
                    .json()?;
                match status["status"].as_str() {
                    Some("succeeded") => return Ok(()),
                    Some(status @ ("failed" | "canceled")) => {
                        return Err(Error::TaskFailed {
                            id: task.task_uid,
                            status: status.to_owned(),
                        });
                    }
                    _ => tokio::time::sleep(Duration::from_millis(25)).await,
                }
            }
        })
        .await
        .map_err(Error::TaskTimeout)?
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
                response.ensure_successful()?;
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
            .ensure_successful()?
            .json()?;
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
        response.ensure_successful()?;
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
                .ensure_successful()?
                .json()?;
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
        let stats: Stats = self
            .request(Method::GET, &format!("indexes/{index}/stats"), None)
            .await?
            .ensure_successful()?
            .json()?;
        Ok(stats.number_of_documents)
    }
    async fn is_processing(&self, index: &str) -> Result<bool> {
        crate::index::validate_name(index)?;
        let stats: Stats = self
            .request(Method::GET, &format!("indexes/{index}/stats"), None)
            .await?
            .ensure_successful()?
            .json()?;
        Ok(stats.is_indexing)
    }
}
