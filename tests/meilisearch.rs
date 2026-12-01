//! Executed against the disposable Meilisearch service in CI.
use serde_json::json;
use spatie_site_search::{
    Document, Hit,
    drivers::{Driver, MeiliSearchDriver},
};

fn application() -> laravel::Application {
    laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create()
}

#[laravel::test(app = application)]
async fn meilisearch_requests_do_not_follow_redirects() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let followed = Arc::new(AtomicUsize::new(0));
    let requests = Arc::clone(&followed);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new()
        .route(
            "/target",
            axum::routing::get(move || {
                requests.fetch_add(1, Ordering::SeqCst);
                async { axum::Json(json!({"numberOfDocuments": 99, "isIndexing": false})) }
            }),
        )
        .fallback(|| async { axum::response::Redirect::temporary("/target") });
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let driver = MeiliSearchDriver::new(&url, Some("test-key".into()), json!({})).unwrap();
    let result = driver.document_count("docs").await;
    server.abort();
    assert!(matches!(result, Err(spatie_site_search::Error::Http(error))
        if error.response().is_some_and(|response| response.status() == 307)));
    assert_eq!(followed.load(Ordering::SeqCst), 0);
}

#[laravel::test(app = application)]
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
            if error.response().is_some_and(|response| response.status() == 400)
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

#[laravel::test(app = application)]
async fn native_http_fakes_cover_search_authentication_parameters_and_errors() {
    use laravel::http::client;
    let http = client::fake()
        .with("https://search.example.test/api/indexes/docs/search", client::sequence()
            .push(json!({"hits": [{"id": "one", "url": "https://spatie.be/blog/rust", "title": "Rust", "score": 0.0, "content": "Rust", "entries": [], "extra": {}}], "estimatedTotalHits": 17}))
            .push(401)
            .push("invalid json")
            .push(client::failed_connection()))
        .prevent_stray_requests();
    let driver = MeiliSearchDriver::new(
        "https://search.example.test/api/",
        Some("test-key".into()),
        json!({}),
    )
    .unwrap();
    let parameters = serde_json::from_value(
        json!({"filter": "extra.category = guide", "q": "wrong", "limit": 99, "offset": 99}),
    )
    .unwrap();
    let results = driver
        .search("docs", "rust", 2, 5, &parameters)
        .await
        .unwrap();
    assert_eq!(
        (results.total_count, results.limit, results.offset),
        (17, 2, 5)
    );
    assert_eq!(results.hits[0].url, "https://spatie.be/blog/rust");
    http.assert_sent(|request| {
        request.has_header("authorization", "Bearer test-key")
            && request.data()
                == json!({"q": "rust", "limit": 2, "offset": 5, "filter": "extra.category = guide"})
    });
    for expected in ["status", "decode", "connection"] {
        let error = driver
            .search("docs", "rust", 2, 5, &parameters)
            .await
            .unwrap_err();
        match (expected, error) {
            ("status", spatie_site_search::Error::Http(client::Error::Status(response))) => {
                assert_eq!(response.status(), 401)
            }
            ("decode", spatie_site_search::Error::Http(client::Error::Decode(_)))
            | ("connection", spatie_site_search::Error::Http(client::Error::Connection(_))) => {}
            (_, error) => panic!("expected {expected}, got {error:?}"),
        }
    }
    http.assert_sent_count(4);
}

#[laravel::test(app = application)]
async fn native_http_waits_for_tasks_and_never_swaps_a_failed_refresh() {
    use laravel::http::{Method, client};
    for terminal in ["succeeded", "failed", "canceled"] {
        let http = client::fake()
            .with(
                "https://search.example.test/tasks/7",
                client::sequence()
                    .push(json!({"status": "enqueued"}))
                    .push(json!({"status": "processing"}))
                    .push(json!({"status": terminal}))
                    .when_empty(json!({"status": "succeeded"})),
            )
            .with(
                "https://search.example.test/*",
                |request: &client::Request| {
                    if request.method() == Method::GET {
                        client::response().status(404)
                    } else {
                        client::response().json(json!({"taskUid": 7}))
                    }
                },
            )
            .prevent_stray_requests();
        let driver =
            MeiliSearchDriver::new("https://search.example.test", None, json!({})).unwrap();
        let result = driver.replace("docs", &[]).await;
        if terminal == "succeeded" {
            result.unwrap();
            http.assert_sent(|request| {
                request.url().ends_with("/swap-indexes")
                    && request.data()[0]["indexes"][0] == "docs"
                    && request.data()[0]["indexes"][1]
                        .as_str()
                        .unwrap()
                        .starts_with("site_search_")
            });
        } else {
            assert!(
                matches!(result, Err(spatie_site_search::Error::TaskFailed { id: 7, status }) if status == terminal)
            );
            http.assert_not_sent(|request| request.url().ends_with("/swap-indexes"));
        }
    }
}
