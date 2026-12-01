//! Native database full-text indexes, kept in the page replacement transaction.
use super::{database::Row, query_tokens};
use crate::{Error, Hit, Result, SearchResults};
use laravel::db::{self, AnyConnection};
use serde_json::{Map, Value};

pub(super) async fn migrate(connection: &AnyConnection) -> Result<()> {
    match connection.driver() {
        db::Driver::Sqlite => {
            connection.query("CREATE VIRTUAL TABLE IF NOT EXISTS site_search_fulltext USING fts5(id UNINDEXED, index_name UNINDEXED, title, content, h1, description, url, tokenize='porter unicode61')").statement().await?;
        }
        db::Driver::MySql | db::Driver::MariaDb => {
            connection.query("CREATE TABLE IF NOT EXISTS site_search_fulltext (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, title TEXT NOT NULL, content LONGTEXT NOT NULL, h1 TEXT NOT NULL, description TEXT NOT NULL, url TEXT NOT NULL, FULLTEXT KEY site_search_native (title, content, h1, description, url)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4").statement().await?;
        }
        db::Driver::Postgres => {
            let exists = connection
                .query("SELECT COUNT(*) FROM pg_ts_config WHERE cfgname = 'site_search'")
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
            if exists == 0 {
                connection.query("CREATE TEXT SEARCH DICTIONARY site_search_stem (TEMPLATE = snowball, Language = english)").statement().await?;
                connection
                    .query("CREATE TEXT SEARCH CONFIGURATION site_search (COPY = simple)")
                    .statement()
                    .await?;
                connection.query("ALTER TEXT SEARCH CONFIGURATION site_search ALTER MAPPING FOR asciiword, asciihword, hword_asciipart, word, hword, hword_part WITH site_search_stem").statement().await?;
            }
            connection.query("CREATE TABLE IF NOT EXISTS site_search_fulltext (id VARCHAR(64) PRIMARY KEY, index_name VARCHAR(100) NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL, h1 TEXT NOT NULL, description TEXT NOT NULL, url TEXT NOT NULL, search_vector tsvector GENERATED ALWAYS AS (setweight(to_tsvector('site_search', content), 'A') || setweight(to_tsvector('site_search', description), 'B') || setweight(to_tsvector('site_search', title || ' ' || h1), 'C') || setweight(to_tsvector('site_search', url), 'D')) STORED)").statement().await?;
            connection.query("CREATE INDEX IF NOT EXISTS site_search_native ON site_search_fulltext USING gin(search_vector)").statement().await?;
        }
    }
    Ok(())
}

pub(super) async fn search(
    connection: &AnyConnection,
    name: &str,
    query: &str,
    limit: usize,
    offset: usize,
    parameters: &Map<String, Value>,
) -> Result<SearchResults> {
    let terms = query_tokens(query, parameters)?;
    let mut result = SearchResults {
        hits: Vec::new(),
        total_count: 0,
        limit,
        offset,
    };
    if terms.is_empty() && !query.trim().is_empty() {
        return Ok(result);
    }
    let limit = i64::try_from(limit).map_err(|e| Error::Configuration(e.to_string()))?;
    let offset = i64::try_from(offset).map_err(|e| Error::Configuration(e.to_string()))?;
    let (total, rows) = if terms.is_empty() {
        let total = db::query!(
            connection,
            "SELECT COUNT(*) FROM site_search_fulltext WHERE index_name = {name}"
        )
        .scalar::<i64>()
        .await?;
        let score = 0.0_f64;
        let rows = db::query!(connection, "SELECT f.id, m.document, {score} AS score FROM site_search_fulltext f JOIN site_search_metadata m ON m.id = f.id WHERE f.index_name = {name} ORDER BY f.url LIMIT {limit} OFFSET {offset}").select_as::<Row>().await?;
        (total, rows)
    } else {
        match connection.driver() {
            db::Driver::Sqlite => {
                let query = terms
                    .iter()
                    .map(|term| format!("\"{term}\"*"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let total = db::query!(connection, "SELECT COUNT(*) FROM site_search_fulltext WHERE site_search_fulltext MATCH {query} AND index_name = {name}").scalar::<i64>().await?;
                let rows = db::query!(connection, "SELECT f.id, m.document, -bm25(site_search_fulltext, 0, 0, 2, 5, 1, 3, 1) AS score FROM site_search_fulltext f JOIN site_search_metadata m ON m.id = f.id WHERE site_search_fulltext MATCH {query} AND f.index_name = {name} ORDER BY score DESC, f.url LIMIT {limit} OFFSET {offset}").select_as::<Row>().await?;
                (total, rows)
            }
            db::Driver::MySql | db::Driver::MariaDb => {
                let query = terms
                    .iter()
                    .map(|term| format!("{term}*"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let total = db::query!(connection, "SELECT COUNT(*) FROM site_search_fulltext WHERE MATCH(title, content, h1, description, url) AGAINST({query} IN BOOLEAN MODE) AND index_name = {name}").scalar::<i64>().await?;
                let rows = db::query!(connection, "SELECT f.id, m.document, MATCH(f.title, f.content, f.h1, f.description, f.url) AGAINST({query} IN BOOLEAN MODE) AS score FROM site_search_fulltext f JOIN site_search_metadata m ON m.id = f.id WHERE MATCH(f.title, f.content, f.h1, f.description, f.url) AGAINST({query} IN BOOLEAN MODE) AND f.index_name = {name} ORDER BY score DESC, f.url LIMIT {limit} OFFSET {offset}").select_as::<Row>().await?;
                (total, rows)
            }
            db::Driver::Postgres => {
                let query = terms
                    .iter()
                    .map(|term| format!("'{term}':*"))
                    .collect::<Vec<_>>()
                    .join(" & ");
                let total = db::query!(connection, "SELECT COUNT(*) FROM site_search_fulltext WHERE search_vector @@ to_tsquery('site_search', {query}) AND index_name = {name}").scalar::<i64>().await?;
                let rows = db::query!(connection, "SELECT f.id, m.document, CAST(ts_rank(f.search_vector, to_tsquery('site_search', {query})) AS DOUBLE PRECISION) AS score FROM site_search_fulltext f JOIN site_search_metadata m ON m.id = f.id WHERE f.search_vector @@ to_tsquery('site_search', {query}) AND f.index_name = {name} ORDER BY score DESC, f.url LIMIT {limit} OFFSET {offset}").select_as::<Row>().await?;
                (total, rows)
            }
        }
    };
    result.total_count = total.unwrap_or(0) as usize;
    for row in rows {
        result.hits.push(Hit {
            id: row.id,
            document: serde_json::from_str(&row.document)?,
            score: row.score,
        });
    }
    Ok(result)
}
