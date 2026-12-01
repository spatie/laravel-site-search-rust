//! Search storage backends. Replacement must keep the old index on failure.
use crate::{Error, Hit, Result, SearchResults};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

mod database;
mod full_text;
mod meilisearch;
mod memory;
pub use database::DatabaseDriver;
pub use meilisearch::MeiliSearchDriver;
pub use memory::ArrayDriver;

/// Application-selectable storage and search contract.
pub trait Driver: Send + Sync + 'static {
    /// Atomically replace a complete logical index.
    fn replace(&self, index: &str, documents: &[Hit]) -> impl Future<Output = Result<()>> + Send;
    /// Search and return a window plus the pre-pagination match count.
    fn search(
        &self,
        index: &str,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &Map<String, Value>,
    ) -> impl Future<Output = Result<SearchResults>> + Send;
    /// Remove an index and its documents.
    fn delete_index(&self, index: &str) -> impl Future<Output = Result<()>> + Send;
    /// List stored logical indexes.
    fn all_index_names(&self) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// Count stored pages.
    fn document_count(&self, index: &str) -> impl Future<Output = Result<usize>> + Send;
    /// Whether the backend is still processing writes.
    fn is_processing(&self, _index: &str) -> impl Future<Output = Result<bool>> + Send {
        async { Ok(false) }
    }
}

pub(crate) fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
}

pub(crate) fn query_tokens(
    query: &str,
    parameters: &Map<String, Value>,
) -> Result<BTreeSet<String>> {
    if !parameters.is_empty() {
        return Err(Error::Configuration(
            "this driver does not support search parameters".into(),
        ));
    }
    let tokens: BTreeSet<_> = tokens(query).collect();
    if tokens.len() > 32 {
        return Err(Error::Configuration(
            "search accepts at most 32 distinct tokens".into(),
        ));
    }
    Ok(tokens)
}

pub(crate) fn weights(hit: &Hit) -> BTreeMap<String, f64> {
    let mut weights = BTreeMap::<String, f64>::new();
    for (text, weight) in [
        (hit.title.as_str(), 8.0),
        (hit.content.as_str(), 1.0),
        (hit.description.as_deref().unwrap_or_default(), 1.0),
    ] {
        let mut occurrences = BTreeMap::<String, usize>::new();
        for token in tokens(text) {
            *occurrences.entry(token).or_default() += 1;
        }
        for (term, count) in occurrences {
            *weights.entry(term).or_default() += count.min(10) as f64 * weight;
        }
    }
    weights
}
