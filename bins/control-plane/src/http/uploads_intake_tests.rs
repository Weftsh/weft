//! What a sender of folders may take of the control plane before anything of it is checked: no byte of an archive is
//! read for an upload that is not there, no more than the upload was made for, and no more folders held of one team
//! than its share.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};

use axum::body::{Bytes, HttpBody};
use axum::http::{Method, Request};
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::upload::{MOST_HELD, MOST_PACKED};

use super::super::router;
use super::super::tests::{AGENT_TOKEN, TOKEN, authed, state};
use super::*;

const PIECE: usize = 1024;

/// An archive that never ends, sent a kilobyte at a time, counting the pieces it was asked for.
struct Endless(Arc<AtomicUsize>);

impl HttpBody for Endless {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        // Stops in the end, so code that reads it all fails the test instead of hanging it.
        if self.0.fetch_add(1, Ordering::SeqCst) > 100_000 {
            return Poll::Ready(None);
        }
        Poll::Ready(Some(Ok(hyper::body::Frame::data(Bytes::from_static(&[b'a'; PIECE])))))
    }
}

/// Sends an endless archive to `path`: the answer, and how many pieces of it were read.
async fn endless(app: &Router, path: &str, length: Option<u64>) -> (StatusCode, Value, usize) {
    let read = Arc::new(AtomicUsize::new(0));
    let mut request = Request::builder()
        .method(Method::PUT)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/gzip");
    if let Some(length) = length {
        request = request.header(header::CONTENT_LENGTH, length);
    }
    let request = request.body(Body::new(Endless(Arc::clone(&read)))).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null), read.load(Ordering::SeqCst))
}

async fn plane() -> Router {
    let app = router(state());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    app
}

/// Asks for an upload of `bytes` for `shop`.
async fn asked(app: &Router, bytes: u64) -> (StatusCode, Value) {
    let body = json!({"bytes": bytes, "sha256": "0".repeat(64)});
    authed(app, Method::POST, "/v1/projects/shop/uploads", Some(body)).await
}

#[tokio::test]
async fn reads_nothing_of_an_archive_whose_project_or_upload_is_not_there() {
    let app = plane().await;
    for path in ["/v1/projects/shop/uploads/upl_none", "/v1/projects/none/uploads/upl_none"] {
        let (status, refused, read) = endless(&app, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
        assert_eq!(read, 0, "{path}: read before it was looked up");
    }
}

#[tokio::test]
async fn reads_no_more_of_an_archive_than_its_upload_was_made_for() {
    let app = plane().await;
    let (_, upload) = asked(&app, 10 * PIECE as u64).await;
    let url = upload["url"].as_str().unwrap();
    let (status, refused, read) = endless(&app, url, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("not upload"), "{refused}");
    assert!((1..=11).contains(&read), "read {read} KB of an archive of 10");
    let (status, refused, read) = endless(&app, url, Some(MOST_PACKED)).await;
    assert_eq!(
        (status, read),
        (StatusCode::BAD_REQUEST, 0),
        "its length says it is another archive: {refused}"
    );
}

#[tokio::test]
async fn reads_nothing_of_an_archive_that_has_arrived_already() {
    let app = plane().await;
    let archive = b"a folder, packed";
    let body = json!({"bytes": archive.len(), "sha256": weft_adapter_crypto::sha256_hex(archive)});
    let (_, upload) = authed(&app, Method::POST, "/v1/projects/shop/uploads", Some(body)).await;
    let url = upload["url"].as_str().unwrap();
    let send = Request::builder()
        .method(Method::PUT)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::from(&archive[..]))
        .unwrap();
    assert_eq!(app.clone().oneshot(send).await.unwrap().status(), StatusCode::OK);
    let (status, refused, read) = endless(&app, url, None).await;
    assert_eq!((status, read), (StatusCode::CONFLICT, 0), "{refused}");
}

#[tokio::test]
async fn holds_no_more_folders_of_one_team_than_its_share() {
    let app = plane().await;
    for n in 0..5 {
        let (status, upload) = asked(&app, MOST_PACKED).await;
        assert_eq!(status, StatusCode::CREATED, "the {n}th of 100 MB: {upload}");
    }
    let (status, refused) = asked(&app, 1).await;
    assert_eq!(status, StatusCode::CONFLICT, "500 MB are held for already: {refused}");
    assert!(refused["message"].as_str().unwrap().contains("weft storage connect"), "{refused}");
    let app = plane().await;
    for _ in 0..MOST_HELD {
        assert_eq!(asked(&app, 1).await.0, StatusCode::CREATED);
    }
    assert_eq!(asked(&app, 1).await.0, StatusCode::CONFLICT, "however small, only so many");
}

/// The whole of an archive leaves the control plane whichever size it is, and the share it took is given back.
#[tokio::test]
async fn hands_a_server_the_whole_of_an_archive_larger_than_one_piece() {
    let app = plane().await;
    let archive: Vec<u8> = (0..300_000u32).map(|n| u8::try_from(n % 251).unwrap()).collect();
    let body = json!({"bytes": archive.len(), "sha256": weft_adapter_crypto::sha256_hex(&archive)});
    let (_, upload) = authed(&app, Method::POST, "/v1/projects/shop/uploads", Some(body)).await;
    let ask = |method: Method, path: String, token: &str, body: Vec<u8>| {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body))
            .unwrap();
        app.clone().oneshot(request)
    };
    let sent = ask(Method::PUT, upload["url"].as_str().unwrap().to_owned(), TOKEN, archive.clone()).await;
    assert_eq!(sent.unwrap().status(), StatusCode::OK);
    let fetch = format!("/v1/agent/uploads/{}", upload["id"].as_str().unwrap());
    for _ in 0..3 {
        let answer = ask(Method::GET, fetch.clone(), AGENT_TOKEN, Vec::new()).await.unwrap();
        assert_eq!(answer.headers()[header::CONTENT_LENGTH], "300000");
        assert_eq!(answer.into_body().collect().await.unwrap().to_bytes(), archive);
    }
}
