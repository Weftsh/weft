//! The dashboard's files as a browser fetches them: compressed copies made at build time, and pages it already
//! has answered with 304.

use axum::http::{Method, StatusCode, header};

use super::router;
use super::session_tests::send;
use super::tests::state;

/// A dashboard with a page and an asset, each beside the Brotli and gzip copies its build writes.
fn compressed_dashboard(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-dashboard-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("_next/static/chunks")).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>Projects</h1>").unwrap();
    std::fs::write(dir.join("index.html.br"), "brotli bytes").unwrap();
    std::fs::write(dir.join("index.html.gz"), "gzip bytes").unwrap();
    std::fs::write(dir.join("_next/static/chunks/app-1a2b.js"), "console.log(1)").unwrap();
    std::fs::write(dir.join("_next/static/chunks/app-1a2b.js.gz"), "gzip js").unwrap();
    std::fs::write(dir.join("404.html"), "<h1>Not here</h1>").unwrap();
    dir
}

#[tokio::test]
async fn sends_the_compressed_copy_a_browser_takes() {
    let mut state = state();
    state.dashboard = Some(compressed_dashboard("encodings"));
    let app = router(state);
    for (accepts, body, encoding) in [
        ("gzip, deflate, br, zstd", "brotli bytes", Some("br")),
        ("gzip", "gzip bytes", Some("gzip")),
        ("br;q=0, gzip;q=0.8", "gzip bytes", Some("gzip")),
        ("identity", "<h1>Projects</h1>", None),
        ("", "<h1>Projects</h1>", None),
    ] {
        let page = send(&app, Method::GET, "/", &[(header::ACCEPT_ENCODING, accepts)], None).await;
        assert_eq!(String::from_utf8_lossy(&page.body), body, "{accepts}");
        let sent = page.headers.get(header::CONTENT_ENCODING).map(|v| v.to_str().unwrap());
        assert_eq!(sent, encoding, "{accepts}");
        // Every answer says it depends on what the browser takes, so no cache hands one browser's to another.
        assert_eq!(page.header(header::VARY), "Accept-Encoding", "{accepts}");
        assert_eq!(page.header(header::CONTENT_TYPE), "text/html; charset=utf-8", "{accepts}");
        assert_eq!(page.header(header::CACHE_CONTROL), "no-cache", "{accepts}");
    }
    // With no Brotli copy of the asset, a browser that takes both gets the gzip one.
    let asset = send(
        &app,
        Method::GET,
        "/_next/static/chunks/app-1a2b.js",
        &[(header::ACCEPT_ENCODING, "br, gzip")],
        None,
    )
    .await;
    assert_eq!(
        (asset.body.as_slice(), asset.header(header::CONTENT_ENCODING)),
        (b"gzip js".as_slice(), "gzip".to_owned())
    );
    assert_eq!(asset.header(header::CONTENT_TYPE), "text/javascript; charset=utf-8");
    // A copy is never what a browser asked for by its own name.
    let copy = send(&app, Method::GET, "/index.html.br", &[], None).await;
    assert_eq!(copy.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn answers_a_page_the_browser_already_has_with_304() {
    let mut state = state();
    let dir = compressed_dashboard("revalidate");
    state.dashboard = Some(dir.clone());
    let app = router(state);
    let first = send(&app, Method::GET, "/", &[(header::ACCEPT_ENCODING, "br")], None).await;
    let tag = first.header(header::ETAG);
    assert!(tag.starts_with('"') || tag.starts_with("W/\""), "{tag}");
    let again =
        send(&app, Method::GET, "/", &[(header::ACCEPT_ENCODING, "br"), (header::IF_NONE_MATCH, &tag)], None)
            .await;
    assert_eq!((again.status, again.body.len()), (StatusCode::NOT_MODIFIED, 0));
    assert_eq!(
        (again.header(header::ETAG), again.header(header::CACHE_CONTROL)),
        (tag.clone(), "no-cache".to_owned())
    );
    // The uncompressed page is another copy, with a tag of its own.
    let plain = send(&app, Method::GET, "/", &[(header::IF_NONE_MATCH, &tag)], None).await;
    assert_eq!((plain.status, plain.body.as_slice()), (StatusCode::OK, b"<h1>Projects</h1>".as_slice()));
    assert_ne!(plain.header(header::ETAG), tag);
    // A new release changes the page: the old tag gets the new page.
    std::fs::write(dir.join("index.html.br"), "the next release's brotli bytes").unwrap();
    let next =
        send(&app, Method::GET, "/", &[(header::ACCEPT_ENCODING, "br"), (header::IF_NONE_MATCH, &tag)], None)
            .await;
    assert_eq!(
        (next.status, next.body.as_slice()),
        (StatusCode::OK, b"the next release's brotli bytes".as_slice())
    );
    let head = send(&app, Method::HEAD, "/", &[(header::ACCEPT_ENCODING, "br")], None).await;
    assert_eq!(
        (head.status, head.body.len(), head.header(header::ETAG)),
        (StatusCode::OK, 0, next.header(header::ETAG))
    );
}
