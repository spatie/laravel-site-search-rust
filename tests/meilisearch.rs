//! Executed against the disposable Meilisearch service in CI.
use serde_json::json;
use spatie_site_search::{
    Document, Hit,
    drivers::{Driver, MeiliSearchDriver},
};

#[tokio::test]
async fn remote_tasks_filters_swaps_and_failed_refresh_preserve_the_active_index() {
    let Ok(url) = std::env::var("SITE_SEARCH_TEST_MEILISEARCH_URL") else {
        return;
    };
    let driver = MeiliSearchDriver::new(
        &url,
        None,
        json!({"filterableAttributes": ["extra.category"]}),
    )
    .unwrap();
    let index = format!("integration_{}", uuid::Uuid::new_v4().simple());
    let pages: Vec<_> = [("first", "guide"), ("second", "news"), ("third", "guide")]
        .map(|(id, category)| Hit {
            id: id.into(),
            score: 0.0,
            document: Document {
                url: format!("https://example.test/{id}"),
                title: "Rust".into(),
                content: "rust content".into(),
                extra: serde_json::from_value(json!({"category": category})).unwrap(),
                ..Document::default()
            },
        })
        .into();
    driver.replace(&index, &pages).await.unwrap();
    assert_eq!(driver.document_count(&index).await.unwrap(), 3);
    assert!(!driver.is_processing(&index).await.unwrap());
    assert!(driver.all_index_names().await.unwrap().contains(&index));
    let results = driver
        .search(
            &index,
            "rust",
            1,
            1,
            &serde_json::from_value(json!({"filter": "extra.category = guide"})).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(results.total_count, 2);
    assert_eq!(results.hits.len(), 1);
    assert_eq!(results.hits[0].extra["category"], "guide");
    let invalid =
        MeiliSearchDriver::new(&url, None, json!({"filterableAttributes": true})).unwrap();
    assert!(matches!(
        invalid.replace(&index, &pages[..1]).await,
        Err(spatie_site_search::Error::Http(error))
            if error.status() == Some(reqwest::StatusCode::BAD_REQUEST)
    ));
    let invalid_document = Hit {
        id: "invalid id".into(),
        ..pages[0].clone()
    };
    assert!(matches!(
        driver.replace(&index, &[invalid_document]).await,
        Err(spatie_site_search::Error::TaskFailed { status, .. }) if status == "failed"
    ));
    assert_eq!(driver.document_count(&index).await.unwrap(), 3);
    driver.replace(&index, &pages[..1]).await.unwrap();
    assert_eq!(driver.document_count(&index).await.unwrap(), 1);
    driver.delete_index(&index).await.unwrap();
    assert!(!driver.all_index_names().await.unwrap().contains(&index));
}
