//! Cases from DefaultIndexTest and SearchResults/HitTest in the PHP suite.
use spatie_site_search::{DefaultIndexer, Document, Entry, Hit, SearchConfig};

#[test]
fn metadata_ignored_subtrees_and_heading_anchors_are_extracted() {
    let config = SearchConfig::new("https://example.test").unwrap();
    let document = DefaultIndexer
        .html(
            "https://example.test/docs?b=2&a=1#old",
            r#"
        <title>This is my page</title><meta name="description" content="This is
        the description"><body><nav><h1 id="ignored">Ignore navigation</h1></nav>
        <h1 id="main-title">Main Title</h1><p>This is the introduction paragraph</p>
        <h2 id="section-one">Section One</h2><p>Installation instructions</p>
        <h3 id="subsection">Subsection</h3><p>This is the subsection content</p>
        <h2>Heading Without ID</h2><p>Content after heading without ID</p>
        <div data-no-index>Ignored content</div><script>Ignored script</script>
        </body>"#,
            &config,
        )
        .unwrap();
    assert_eq!(document.url, "https://example.test/docs?a=1&b=2");
    assert_eq!(document.title, "This is my page");
    assert_eq!(document.h1.as_deref(), Some("Main Title"));
    assert_eq!(
        document.description.as_deref(),
        Some("This is the description")
    );
    assert_eq!(
        document.entries,
        [
            ("Main Title", Some("main-title")),
            ("This is the introduction paragraph", Some("main-title")),
            ("Section One", Some("section-one")),
            ("Installation instructions", Some("section-one")),
            ("Subsection", Some("subsection")),
            ("This is the subsection content", Some("subsection")),
            ("Heading Without ID", None),
            ("Content after heading without ID", None),
        ]
        .map(|(text, anchor)| Entry {
            text: text.into(),
            anchor: anchor.map(str::to_owned)
        })
    );
    assert!(!document.content.contains("Ignored"));
    assert!(!document.content.contains("Ignore navigation"));
}

#[test]
fn hits_offer_safe_bounded_snippets_title_fallback_and_matching_deep_links() {
    let document = Document {
        url: "https://example.test/page#old".into(),
        h1: Some("Fallback title".into()),
        content: format!(
            "{} quick brown <script>alert(1)</script> {}",
            "filler ".repeat(100),
            "tail ".repeat(100)
        ),
        entries: vec![Entry {
            text: "quick brown".into(),
            anchor: Some("new-section".into()),
        }],
        ..Document::default()
    };
    let hit = Hit {
        id: "id".into(),
        document,
        score: 0.0,
    };
    assert_eq!(hit.title(), Some("Fallback title"));
    assert_eq!(
        hit.url_with_anchor("quick"),
        "https://example.test/page#new-section"
    );
    assert_eq!(
        hit.url_with_anchor("qui"),
        "https://example.test/page#new-section"
    );
    assert_eq!(
        hit.url_with_anchor("absent"),
        "https://example.test/page#old"
    );
    let snippet = hit.highlighted_snippet("quick brown", 12).unwrap();
    assert!(snippet.contains("<em>quick</em> <em>brown</em>"));
    assert!(snippet.contains("&lt;script&gt;"));
    assert!(!snippet.contains("<script>"));
    assert!(snippet.len() < 200);
    assert!(
        hit.highlighted_snippet("qui", 5)
            .unwrap()
            .contains("<em>quick</em>")
    );
    assert!(hit.highlighted_snippet("quick", 0).is_none());
}
