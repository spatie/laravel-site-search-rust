//! Storage lifecycle and pagination cases adapted from the PHP driver suites.
#![cfg(feature = "database-sqlite")]
use laravel::{
    config::database::{ConnectionConfig, Database},
    db::DatabaseManager,
};
use spatie_site_search::{
    Document, Hit,
    drivers::{ArrayDriver, DatabaseDriver, Driver},
};

async fn contract(driver: impl Driver) {
    let pages: Vec<_> = [
        ("a", "Rust tutorial", "learn rust"),
        ("b", "Other", "rust rust"),
        ("c", "Guide", "rust"),
    ]
    .map(|(id, title, content)| Hit {
        id: id.into(),
        document: Document {
            url: format!("https://example.test/{id}"),
            title: title.into(),
            content: content.into(),
            description: Some("Description".into()),
            extra: serde_json::from_value(serde_json::json!({"category": "guide"})).unwrap(),
            date_modified_timestamp: Some(1_700_000_000),
            ..Document::default()
        },
        score: 0.0,
    })
    .into();
    driver.replace("docs", &pages).await.unwrap();
    assert_eq!(driver.document_count("docs").await.unwrap(), 3);
    assert_eq!(driver.all_index_names().await.unwrap(), ["docs"]);
    assert!(!driver.is_processing("docs").await.unwrap());
    let results = driver
        .search("docs", "rust", 1, 1, &Default::default())
        .await
        .unwrap();
    assert_eq!(
        (results.total_count, results.limit, results.offset),
        (3, 1, 1)
    );
    assert_eq!(results.hits[0].id, "b");
    assert_eq!(results.hits[0].score, 2.0);
    assert_eq!(results.hits[0].extra["category"], "guide");
    assert_eq!(results.hits[0].date_modified_timestamp, Some(1_700_000_000));
    assert_eq!(
        driver
            .search("docs", "rust", 0, 0, &Default::default())
            .await
            .unwrap()
            .total_count,
        3
    );
    assert!(
        driver
            .search("other", "rust", 20, 0, &Default::default())
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        driver
            .search(
                "docs",
                "rust",
                20,
                0,
                &serde_json::from_value(serde_json::json!({"filter": "category=guide"})).unwrap()
            )
            .await
            .is_err()
    );
    driver.replace("docs", &pages[..1]).await.unwrap();
    assert_eq!(driver.document_count("docs").await.unwrap(), 1);
    driver.delete_index("docs").await.unwrap();
    assert_eq!(driver.document_count("docs").await.unwrap(), 0);
}

#[tokio::test]
async fn database_and_memory_share_the_search_contract() {
    contract(ArrayDriver::default()).await;
    let connection = DatabaseManager::new(&Database::default(), ".")
        .connect(ConnectionConfig::new("sqlite::memory:"))
        .unwrap();
    let driver = DatabaseDriver::new(connection);
    driver.migrate().await.unwrap();
    contract(driver).await;
}

#[tokio::test]
async fn failed_database_replacement_rolls_back_deleted_pages_and_terms() {
    let connection = DatabaseManager::new(&Database::default(), ".")
        .connect(ConnectionConfig::new("sqlite::memory:"))
        .unwrap();
    let driver = DatabaseDriver::new(connection.clone());
    driver.migrate().await.unwrap();
    let page = Hit {
        id: "one".into(),
        document: Document {
            url: "https://example.test".into(),
            content: "preserved".into(),
            ..Document::default()
        },
        score: 0.0,
    };
    driver
        .replace("docs", std::slice::from_ref(&page))
        .await
        .unwrap();
    assert_eq!(
        connection
            .query("SELECT term FROM site_search_terms WHERE page_id = 'one'")
            .scalar::<String>()
            .await
            .unwrap()
            .as_deref(),
        Some("0d8da7dc169a0c12f0a6f121b819ca38b055b6e2440830f3453bb6c17d3c3106")
    );
    assert!(driver.replace("docs", &[page.clone(), page]).await.is_err());
    let result = driver
        .search("docs", "preserved", 20, 0, &Default::default())
        .await
        .unwrap();
    assert_eq!(result.total_count, 1);
    assert_eq!(result.hits[0].id, "one");
}

#[tokio::test]
async fn native_full_text_supports_prefixes_stemming_browsing_and_transactional_refresh() {
    let url =
        std::env::var("SITE_SEARCH_TEST_DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".into());
    let connection = DatabaseManager::new(&Database::default(), ".")
        .connect(ConnectionConfig::new(url))
        .unwrap();
    let backend = connection.driver();
    let driver = DatabaseDriver::new(connection).full_text();
    driver.migrate().await.unwrap();
    driver.migrate().await.unwrap();
    let index = format!("native_{}", uuid::Uuid::new_v4().simple());
    let pages: Vec<_> = [
        ("first", "Authentication implementation running"),
        ("second", "Authentication policies"),
        ("third", "Unrelated subjects"),
    ]
    .map(|(suffix, content)| Hit {
        id: format!("{index}_{suffix}"),
        document: Document {
            url: format!("https://example.test/{suffix}"),
            content: content.into(),
            ..Document::default()
        },
        score: 0.0,
    })
    .into();
    driver.replace(&index, &pages).await.unwrap();
    let result = driver
        .search(&index, "auth", 1, 1, &Default::default())
        .await
        .unwrap();
    assert_eq!((result.total_count, result.hits.len()), (2, 1));
    assert!(result.hits[0].content.contains("Authentication"));
    let browse = driver
        .search(&index, "  ", 1, 2, &Default::default())
        .await
        .unwrap();
    assert_eq!(browse.total_count, 3);
    assert!(browse.hits[0].url.ends_with("/third"));
    if backend != laravel::db::Driver::MySql && backend != laravel::db::Driver::MariaDb {
        assert_eq!(
            driver
                .search(&index, "runs", 10, 0, &Default::default())
                .await
                .unwrap()
                .total_count,
            1
        );
        assert_eq!(
            driver
                .search(&index, "auth imple", 10, 0, &Default::default())
                .await
                .unwrap()
                .total_count,
            1
        );
    }
    assert_eq!(
        driver
            .search("missing", "auth", 10, 0, &Default::default())
            .await
            .unwrap()
            .total_count,
        0
    );
    assert!(
        driver
            .search(&index, "()\"+-:*", 10, 0, &Default::default())
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        driver
            .replace(&index, &[pages[0].clone(), pages[0].clone()])
            .await
            .is_err()
    );
    assert_eq!(
        driver
            .search(&index, "auth", 10, 0, &Default::default())
            .await
            .unwrap()
            .total_count,
        2
    );
    driver.replace(&index, &pages[2..]).await.unwrap();
    assert_eq!(
        driver
            .search(&index, "auth", 10, 0, &Default::default())
            .await
            .unwrap()
            .total_count,
        0
    );
    driver.delete_index(&index).await.unwrap();
}
