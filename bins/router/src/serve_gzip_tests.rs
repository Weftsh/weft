//! A build's files as a visitor's browser fetches them, as Vercel sends them: text gzipped for a browser that
//! takes it, a tag, `304` for a file the browser has, and revalidated on every visit.

use std::io::Read;

use axum::http::{HeaderMap, Request};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_testkit::TempDir;

use super::tests::data;
use super::*;
use crate::router;

const PAGE: &str = "builds/prj_1/rev_1/dist/guide.html";

async fn fetch(app: &axum::Router, path: &str, asked: &[(&str, &str)]) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().uri(path).header("host", "shop.weft.test");
    for (name, value) in asked {
        request = request.header(*name, *value);
    }
    let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.into_body().collect().await.unwrap().to_bytes().to_vec())
}

fn gunzip(bytes: &[u8]) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes).read_to_string(&mut text).unwrap();
    text
}

fn with_a_long_page() -> (TempDir, String) {
    let dir = data();
    let page = "<p>A page long enough to be worth compressing.</p>\n".repeat(60);
    std::fs::write(dir.path().join(PAGE), &page).unwrap();
    (dir, page)
}

#[tokio::test]
async fn sends_text_gzipped_to_a_browser_that_takes_it() {
    let (dir, page) = with_a_long_page();
    let app = router(Arc::new(RouterState::new(dir.path())));
    let (status, headers, body) = fetch(&app, "/guide", &[("accept-encoding", "gzip, deflate, br")]).await;
    assert_eq!((status, headers["content-encoding"].to_str().unwrap()), (StatusCode::OK, "gzip"));
    assert!(body.len() < page.len() / 4, "{} bytes of {}", body.len(), page.len());
    assert_eq!(gunzip(&body), page);
    assert_eq!(headers["vary"], "Accept-Encoding");
    assert_eq!(headers["content-type"], "text/html; charset=utf-8");
    // Vercel's own default for a static file, and the deploy's headers still on it.
    assert_eq!(headers["cache-control"], "public, max-age=0, must-revalidate");
    assert_eq!(headers["x-frame-options"], "DENY");
    // Kept once made: the same bytes again.
    assert_eq!(fetch(&app, "/guide", &[("accept-encoding", "gzip")]).await.2, body);
    // A browser that does not take gzip gets the file as it is.
    let (_, plain, as_is) = fetch(&app, "/guide", &[]).await;
    assert_eq!((plain.get("content-encoding"), as_is.as_slice()), (None, page.as_bytes()));
    // Too short to be worth it, or not text: as it is, whatever the browser takes.
    let (_, short, _) = fetch(&app, "/", &[("accept-encoding", "gzip")]).await;
    assert_eq!(short.get("content-encoding"), None);
    std::fs::write(dir.path().join("builds/prj_1/rev_1/dist/photo.png"), vec![0u8; 4096]).unwrap();
    let (_, image, _) = fetch(&app, "/photo.png", &[("accept-encoding", "gzip")]).await;
    assert_eq!(image.get("content-encoding"), None);
}

#[tokio::test]
async fn answers_a_file_the_browser_has_with_304() {
    let (dir, page) = with_a_long_page();
    let app = router(Arc::new(RouterState::new(dir.path())));
    let (_, first, _) = fetch(&app, "/guide", &[("accept-encoding", "gzip")]).await;
    let tag = first["etag"].to_str().unwrap().to_owned();
    let (status, again, body) =
        fetch(&app, "/guide", &[("accept-encoding", "gzip"), ("if-none-match", &tag)]).await;
    assert_eq!(
        (status, body.len(), again["etag"].to_str().unwrap()),
        (StatusCode::NOT_MODIFIED, 0, tag.as_str())
    );
    // The file as it is has a tag of its own.
    let (status, plain, _) = fetch(&app, "/guide", &[("if-none-match", &tag)]).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(plain["etag"].to_str().unwrap(), tag);
    // Written again (a build of the same revision on this server), the old tag gets the new file.
    let newer = format!("{page}<p>and one more line</p>\n");
    std::fs::write(dir.path().join(PAGE), &newer).unwrap();
    let (status, _, body) =
        fetch(&app, "/guide", &[("accept-encoding", "gzip"), ("if-none-match", &tag)]).await;
    assert_eq!((status, gunzip(&body)), (StatusCode::OK, newer));
}

/// A large file held whole for each visitor who asks for it would let a few hundred slow ones take the server's memory.
#[tokio::test]
async fn sends_a_large_file_as_it_is_read_and_never_holds_it_whole() {
    let dir = data();
    let video: Vec<u8> = (0..1_000_000u32).map(|at| u8::try_from(at % 253).unwrap()).collect();
    std::fs::write(dir.path().join("builds/prj_1/rev_1/dist/video.mp4"), &video).unwrap();
    let app = router(Arc::new(RouterState::new(dir.path())));
    let request = |method| {
        let request = Request::builder().method(method).uri("/video.mp4").header("host", "shop.weft.test");
        app.clone().oneshot(request.body(Body::empty()).unwrap())
    };
    let response = request("GET").await.unwrap();
    assert_eq!(response.headers()["content-length"], "1000000");
    let (mut body, mut sent, mut largest) = (response.into_body(), Vec::new(), 0);
    while let Some(piece) = body.frame().await {
        let piece = piece.unwrap().into_data().unwrap();
        largest = largest.max(piece.len());
        sent.extend_from_slice(&piece);
    }
    assert!(sent == video, "every byte, in order");
    assert!(largest <= 64 * 1024, "held {largest} bytes of it at once");
    // `HEAD` says how long it is, and sends none of it.
    let head = request("HEAD").await.unwrap();
    assert_eq!(head.headers()["content-length"], "1000000");
    assert!(head.into_body().collect().await.unwrap().to_bytes().is_empty());
}
