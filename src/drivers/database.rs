use super::{Driver, query_tokens, weights};
use crate::{Document, Hit, Result, SearchResults};
use laravel::db::{self, AnyConnection};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Persistent search using a native application database connection.
#[derive(Clone, Debug)]
pub struct DatabaseDriver {
    connection: AnyConnection,
    full_text: bool,
}

#[derive(db::FromRow)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) document: String,
    pub(super) score: f64,
}

impl DatabaseDriver {
    /// Keep connection and backend selection in the application.
    pub fn new(connection: AnyConnection) -> Self {
        Self {
            connection,
            full_text: false,
        }
    }

    /// Opt into native FTS5, MySQL FULLTEXT or PostgreSQL tsvector search.
    /// Supports prefixes and empty-query browsing with backend-specific ranking.
    pub fn full_text(mut self) -> Self {
        self.full_text = true;
        self
    }

    /// Explicitly create package tables. Existing page-only indexes should be
    /// crawled again to populate document metadata after upgrading.
    pub async fn migrate(&self) -> Result<()> {
        let mysql = matches!(
            self.connection.driver(),
            db::Driver::MySql | db::Driver::MariaDb
        );
        if mysql {
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_pages (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, url LONGTEXT NOT NULL, title LONGTEXT NOT NULL, content LONGTEXT NOT NULL, KEY site_search_index_name (index_name)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_terms (term VARCHAR(64) NOT NULL, page_id VARCHAR(64) NOT NULL, score DOUBLE PRECISION NOT NULL, PRIMARY KEY (term, page_id), KEY site_search_page_id (page_id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_metadata (id VARCHAR(64) PRIMARY KEY, document LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin").statement().await?;
        } else {
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_pages (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL)").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_terms (term VARCHAR(64) NOT NULL, page_id VARCHAR(64) NOT NULL, score DOUBLE PRECISION NOT NULL, PRIMARY KEY (term, page_id))").statement().await?;
            self.connection.query("CREATE TABLE IF NOT EXISTS site_search_metadata (id VARCHAR(64) PRIMARY KEY, document TEXT NOT NULL)").statement().await?;
            self.connection.query("CREATE INDEX IF NOT EXISTS site_search_index_name ON site_search_pages (index_name)").statement().await?;
            self.connection
                .query(
                    "CREATE INDEX IF NOT EXISTS site_search_page_id ON site_search_terms (page_id)",
                )
                .statement()
                .await?;
        }
        super::full_text::migrate(&self.connection).await
    }
}

impl Driver for DatabaseDriver {
    async fn replace(&self, name: &str, pages: &[Hit]) -> Result<()> {
        self.connection.transaction_with_attempts(3, async |tx| {
            db::query!(tx, "DELETE FROM site_search_fulltext WHERE index_name = {name}").delete().await?;
            db::query!(tx, "DELETE FROM site_search_terms WHERE page_id IN (SELECT id FROM site_search_pages WHERE index_name = {name})").delete().await?;
            db::query!(tx, "DELETE FROM site_search_metadata WHERE id IN (SELECT id FROM site_search_pages WHERE index_name = {name})").delete().await?;
            db::query!(tx, "DELETE FROM site_search_pages WHERE index_name = {name}").delete().await?;
            for page in pages {
                let document = serde_json::to_string(&page.document).map_err(|e| laravel::Error::from(std::io::Error::other(e)))?;
                db::query!(tx, "INSERT INTO site_search_pages (id, index_name, url, title, content) VALUES ({page.id}, {name}, {page.url}, {page.title}, {page.content})").insert().await?;
                db::query!(tx, "INSERT INTO site_search_metadata (id, document) VALUES ({page.id}, {document})").insert().await?;
                let h1 = page.h1.as_deref().unwrap_or_default();
                let description = page.description.as_deref().unwrap_or_default();
                db::query!(tx, "INSERT INTO site_search_fulltext (id, index_name, title, content, h1, description, url) VALUES ({page.id}, {name}, {page.title}, {page.content}, {h1}, {description}, {page.url})").insert().await?;
                let rows: Vec<_> = weights(page).into_iter().map(|(term, score)| (format!("{:x}", Sha256::digest(term)), &page.id, score)).collect();
                for batch in rows.chunks(250) {
                    db::query!(tx, "INSERT INTO site_search_terms (term, page_id, score) VALUES {...batch(0, 1, 2)}").insert().await?;
                }
            }
            Ok(())
        }).await?;
        Ok(())
    }

    async fn search(
        &self,
        name: &str,
        query: &str,
        limit: usize,
        offset: usize,
        parameters: &Map<String, Value>,
    ) -> Result<SearchResults> {
        if self.full_text {
            return super::full_text::search(
                &self.connection,
                name,
                query,
                limit,
                offset,
                parameters,
            )
            .await;
        }
        let terms = query_tokens(query, parameters)?;
        let mut results = SearchResults {
            hits: Vec::new(),
            total_count: 0,
            limit,
            offset,
        };
        if terms.is_empty() {
            return Ok(results);
        }
        let count = terms.len() as i64;
        let terms: Vec<_> = terms
            .iter()
            .map(|term| format!("{:x}", Sha256::digest(term)))
            .collect();
        let limit = i64::try_from(limit).map_err(|e| crate::Error::Configuration(e.to_string()))?;
        let offset =
            i64::try_from(offset).map_err(|e| crate::Error::Configuration(e.to_string()))?;
        let connection = &self.connection;
        let total = db::query!(connection, "SELECT COUNT(*) FROM site_search_pages p JOIN (SELECT page_id FROM site_search_terms WHERE term IN ({...terms}) GROUP BY page_id HAVING COUNT(*) = {count}) matched ON p.id = matched.page_id WHERE p.index_name = {name}").scalar::<i64>().await?.unwrap_or(0);
        results.total_count = total as usize;
        let rows = db::query!(connection, "SELECT p.id, m.document, matched.score FROM site_search_pages p JOIN site_search_metadata m ON m.id = p.id JOIN (SELECT page_id, SUM(score) AS score FROM site_search_terms WHERE term IN ({...terms}) GROUP BY page_id HAVING COUNT(*) = {count}) matched ON p.id = matched.page_id WHERE p.index_name = {name} ORDER BY matched.score DESC, p.url ASC LIMIT {limit} OFFSET {offset}").select_as::<Row>().await?;
        for row in rows {
            let document: Document = serde_json::from_str(&row.document)?;
            results.hits.push(Hit {
                id: row.id,
                document,
                score: row.score,
            });
        }
        Ok(results)
    }

    async fn delete_index(&self, index: &str) -> Result<()> {
        self.replace(index, &[]).await
    }

    async fn all_index_names(&self) -> Result<Vec<String>> {
        #[derive(db::FromRow)]
        struct Name {
            index_name: String,
        }
        Ok(self
            .connection
            .query("SELECT DISTINCT index_name FROM site_search_pages ORDER BY index_name")
            .select_as::<Name>()
            .await?
            .into_iter()
            .map(|row| row.index_name)
            .collect())
    }

    async fn document_count(&self, index: &str) -> Result<usize> {
        let connection = &self.connection;
        Ok(db::query!(
            connection,
            "SELECT COUNT(*) FROM site_search_pages WHERE index_name = {index}"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0) as usize)
    }
}
