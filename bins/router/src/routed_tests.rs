//! Where a `vercel.json` rewrite sends a request: the build's files or its own app, never another address the server
//! can reach. The router runs in the server's own network, where every app's port, the cloud's metadata service and
//! whatever else listens on loopback answer it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// A listener that answers `name` and what it was asked, and counts who reached it.
async fn listener(name: &'static str) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (address, reached) = (listener.local_addr().unwrap().to_string(), Arc::new(AtomicUsize::new(0)));
    let count = Arc::clone(&reached);
    let app = axum::Router::new().fallback(any(move |request: Request| {
        count.fetch_add(1, Ordering::SeqCst);
        async move { format!("{name} {}", request.uri()) }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, reached)
}

/// An app listening at `upstream` whose build rewrites `/x/(.*)` to `destination`.
fn app(upstream: &str, destination: &str) -> TempDir {
    let dir = TempDir::new("router-rewrite");
    let routes = json!({"routes": [
        {"host": "api.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Vercel", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "headers": [],
        "rewrites": [{"source": "/x/(.*)", "destination": destination, "when": {"has": [], "missing": []}}],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

async fn get(dir: &TempDir, path: &str) -> (StatusCode, String) {
    let request = Request::builder().uri(path).header("host", "api.weft.test").body(Body::empty()).unwrap();
    let response = router(Arc::new(RouterState::new(dir.path()))).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_rewrite_never_reaches_another_address_on_the_server() {
    let (upstream, _) = listener("the app").await;
    let (other, reached) = listener("another app").await;
    // The deploy's own destination names the address, or the visitor does, through what the destination fills.
    let attacks = [
        (format!("@{other}/$1"), "/x/v1/users".to_owned()),
        (format!(":80@{other}/$1"), "/x/v1/users".to_owned()),
        ("$1".to_owned(), format!("/x/@{other}/keys")),
        ("$1".to_owned(), format!("/x/http://{other}/keys")),
    ];
    for (destination, path) in attacks {
        let (status, body) = get(&app(&upstream, &destination), &path).await;
        assert_eq!(reached.load(Ordering::SeqCst), 0, "{destination} for {path} reached another app: {body}");
        assert!(status == StatusCode::OK && body.starts_with("the app /"), "{destination}: {status} {body}");
    }
}

#[tokio::test]
async fn a_destination_with_no_leading_slash_is_a_path_from_the_sites_root() {
    let (upstream, _) = listener("the app").await;
    let (_, body) = get(&app(&upstream, "docs/$1?from=x"), "/x/intro").await;
    assert_eq!(body, "the app /docs/intro?from=x");
}
