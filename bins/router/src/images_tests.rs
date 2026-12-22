//! An optimised image is one its visitor may have: `/_vercel/image` asks the build for it as they would, so what its
//! redirects or its middleware keep from them at its own path is kept from them here, however the path is written.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::HeaderMap;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::RouteEntry;
use weft_testkit::TempDir;
use weft_testkit::image_optimizer::TINY_PNG;

use super::*;
use crate::{RouterState, router};

/// The app: middleware that lets nobody but a member under `/private`, and functions, counted.
async fn app() -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (address, called) = (listener.local_addr().unwrap().to_string(), Arc::new(AtomicUsize::new(0)));
    let count = Arc::clone(&called);
    let app = axum::Router::new().fallback(any(move |request: Request| {
        let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-");
        let guarded = request.uri().path().starts_with("/private") && header("cookie") != "member=yes";
        let answer = match header("x-weft-function") {
            "_middleware" if guarded => (StatusCode::UNAUTHORIZED, "Members only").into_response(),
            "_middleware" => [("x-middleware-next", "1")].into_response(),
            _ => {
                count.fetch_add(1, Ordering::SeqCst);
                ([("content-type", "image/png")], TINY_PNG).into_response()
            }
        };
        std::future::ready(answer)
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, called)
}

/// A build whose `files` its static files are, optimised at 4 and 640 wide, with `change` made to its deploy.
fn build(upstream: &str, change: impl FnOnce(&mut Value)) -> TempDir {
    let dir = TempDir::new("router-images");
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let files = dir.path().join("builds/prj_1/rev_1/out");
    std::fs::create_dir_all(files.join("private")).unwrap();
    for name in ["photo.png", "0a1b2c", "private/photo.png"] {
        std::fs::write(files.join(name), TINY_PNG).unwrap();
    }
    std::fs::write(files.join("private/members.json"), "[\"ada\"]").unwrap();
    std::fs::write(files.join("logo.svg"), "<svg/>").unwrap();
    let mut spec = json!({
        "source": "Vercel", "build": {"output_directory": "out", "env": {}},
        "services": [], "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [],
        "images": {"sizes": [4, 640], "formats": ["image/webp"], "remote": [], "minimum_cache_ttl": null},
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    change(&mut spec);
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

/// A build output behind middleware that every path goes through, then its files, then a function.
fn with_middleware(spec: &mut Value) {
    let middleware = RouteEntry {
        src: "^/.*$".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let rest = RouteEntry { src: "/.*".to_owned(), dest: Some("/fn".to_owned()), ..RouteEntry::default() };
    spec["services"] = json!([{"name": "web", "command": "node .weft/function-host.mjs", "kind": "Web"}]);
    spec["output"] = serde_json::to_value(weft_domain::BuildOutput {
        routes: vec![
            weft_domain::OutputRoute::Route(middleware),
            weft_domain::OutputRoute::Phase("filesystem".to_owned()),
            weft_domain::OutputRoute::Route(rest),
        ],
        functions: vec!["fn".to_owned(), "_middleware".to_owned()],
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
        bun: Vec::new(),
        overrides: Vec::new(),
    })
    .unwrap();
}

/// What `/_vercel/image` answers for `url`, 4 wide, to a visitor with `headers`.
async fn optimised(dir: &TempDir, url: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Vec<u8>) {
    let uri = format!("/_vercel/image?url={url}&w=4");
    let mut request = Request::builder().uri(uri).header("host", "shop.weft.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let app = router(Arc::new(RouterState::new(dir.path())));
    let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.into_body().collect().await.unwrap().to_bytes().to_vec())
}

const TAKES_WEBP: (&str, &str) = ("accept", "image/webp,*/*");

#[tokio::test]
async fn an_image_the_middleware_keeps_from_a_visitor_is_kept_from_them_here_too() {
    let (upstream, _) = app().await;
    let dir = build(&upstream, with_middleware);
    let member = [TAKES_WEBP, ("cookie", "member=yes")];
    let (status, headers, body) = optimised(&dir, "/private/photo.png", &member).await;
    assert_eq!((status, ImageFormat::sniff(&body)), (StatusCode::OK, Some(ImageFormat::Webp)));
    assert_eq!(headers["cache-control"], "private, max-age=60, must-revalidate", "kept by no shared cache");
    // After a member's was made and kept, as before: nobody else is given it.
    for url in
        ["/private/photo.png", "/%2570rivate/photo.png", "//private/photo.png", "/x/../private/photo.png"]
    {
        let (status, _, body) = optimised(&dir, url, &[TAKES_WEBP]).await;
        assert!(status.is_client_error() && ImageFormat::sniff(&body).is_none(), "{url}: {status}");
    }
    let (status, _, _) = optimised(&dir, "/photo.png", &[TAKES_WEBP]).await;
    assert_eq!(status, StatusCode::OK, "what it lets everyone have, everyone has");
}

#[tokio::test]
async fn an_image_behind_a_redirect_is_not_shown_past_it() {
    let dir = build("127.0.0.1:1", |spec| {
        spec["redirects"] = json!([{
            "source": "/private/(.*)", "destination": "/sign-in", "status": 307,
            "when": {"has": [], "missing": [{"field": "cookie", "key": "member", "value": null}]}
        }]);
    });
    assert_eq!(optimised(&dir, "/private/photo.png", &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(optimised(&dir, "/private/photo.png", &[("cookie", "member=yes")]).await.0, StatusCode::OK);
}

#[tokio::test]
async fn asks_a_build_for_its_files_alone_and_never_calls_its_functions() {
    let (upstream, called) = app().await;
    let dir = build(&upstream, with_middleware);
    assert_eq!(optimised(&dir, "/made/by/a/function.png", &[]).await.0, StatusCode::NOT_FOUND);
    let dir = build(&upstream, |spec| {
        spec["services"] = json!([{"name": "web", "command": "node server.js", "kind": "Web"}]);
    });
    assert_eq!(optimised(&dir, "/made/by/the/app.png", &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(called.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn serves_images_and_nothing_else_of_a_build() {
    let dir = build("127.0.0.1:1", |_| ());
    let (status, _, body) = optimised(&dir, "/private/members.json", &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", String::from_utf8_lossy(&body));
    // An image by any name is made smaller; one Weft cannot make smaller goes as it is.
    let (status, headers, _) = optimised(&dir, "/0a1b2c", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "image/webp"));
    assert_eq!(headers["cache-control"], "public, max-age=60, must-revalidate");
    let (status, headers, body) = optimised(&dir, "/logo.svg", &[TAKES_WEBP]).await;
    assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "image/svg+xml"));
    assert_eq!(body, b"<svg/>");
}
