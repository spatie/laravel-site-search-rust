use super::{Driver, query_tokens, weights};
use crate::{Hit, Result, SearchResults};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::RwLock;

/// Shared in-memory indexes for tests and short-lived applications.
#[derive(Clone, Debug, Default)]
pub struct ArrayDriver {
    indexes: Arc<RwLock<BTreeMap<String, Vec<Hit>>>>,
}

impl Driver for ArrayDriver {
    async fn replace(&self, index: &str, documents: &[Hit]) -> Result<()> {
        self.indexes
            .write()
            .await
            .insert(index.into(), documents.to_vec());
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
        let terms = query_tokens(query, parameters)?;
        let indexes = self.indexes.read().await;
        let mut hits = Vec::new();
        if !terms.is_empty() {
            for hit in indexes.get(index).into_iter().flatten() {
                let weights = weights(hit);
                if terms.iter().all(|term| weights.contains_key(term)) {
                    let score: f64 = terms.iter().map(|term| weights[term]).sum();
                    hits.push((hit, score));
                }
            }
        }
        hits.sort_by(|(a, a_score), (b, b_score)| {
            b_score.total_cmp(a_score).then_with(|| a.url.cmp(&b.url))
        });
        let total_count = hits.len();
        Ok(SearchResults {
            hits: hits
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(hit, score)| Hit {
                    score,
                    ..hit.clone()
                })
                .collect(),
            total_count,
            limit,
            offset,
        })
    }
    async fn delete_index(&self, index: &str) -> Result<()> {
        self.indexes.write().await.remove(index);
        Ok(())
    }
    async fn all_index_names(&self) -> Result<Vec<String>> {
        Ok(self.indexes.read().await.keys().cloned().collect())
    }
    async fn document_count(&self, index: &str) -> Result<usize> {
        Ok(self.indexes.read().await.get(index).map_or(0, Vec::len))
    }
}
