//! A rule in front of a build's files or its app holds however a visitor writes the path (decision 0049), and an app
//! is still sent the visitor's own spelling; and a redirect within a site never leads off it.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// A build whose `/admin/` is redirected to sign in, with a file under it; its app, if any, listens at `upstream`.
fn build(upstream: Option<&str>) -> TempDir {
    let dir = TempDir::new("router-spelling");
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let files = dir.path().join("builds/prj_1/rev_1/dist");
    std::fs::create_dir_all(files.join("admin")).unwrap();
    std::fs::write(files.join("admin/report.txt"), "for signed-in people").unwrap();
    std::fs::write(files.join("about.html"), "about").unwrap();
    let service = json!({"name": "web", "command": "node server.js", "kind": "Web"});
    let when = json!({"has": [], "missing": []});
    let spec = json!({
        "source": "Vercel", "build": {"output_directory": "dist", "env": {}},
        "services": upstream.map(|_| service).into_iter().collect::<Vec<_>>(),
        "redirects": [{"source": "/admin/:path*", "destination": "/login", "status": 307, "when": when}],
        "headers": [], "rewrites": [],
        "url_style": {"clean_urls": true, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    if let Some(upstream) = upstream {
        let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
        std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    }
    dir
}

async fn get(dir: &TempDir, path: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder().uri(path).header("host", "shop.weft.test").body(Body::empty()).unwrap();
    let response = router(Arc::new(RouterState::new(dir.path()))).oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_redirect_in_front_of_a_folder_stands_in_front_of_every_spelling_of_it() {
    let dir = build(None);
    for path in [
        "/admin/report.txt",
        "/%61dmin/report.txt",
        "//admin/report.txt",
        "/admin//report.txt",
        "/./admin/report.txt",
        "/x/%2e%2e/admin/report.txt",
        "/\\admin/report.txt",
    ] {
        let (status, headers, body) = get(&dir, path).await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT, "{path}: {body}");
        assert_eq!(headers[header::LOCATION], "/login", "{path}");
    }
    let (status, _, body) = get(&dir, "/admin%2Freport.txt").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a name with a slash in it is no file's: {body}");
}

#[tokio::test]
async fn an_app_is_sent_the_path_as_its_visitor_wrote_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new()
        .fallback(any(|request: Request| async move { format!("the app at {}", request.uri()) }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = build(Some(&upstream));
    for path in ["/files/a%2Fb/%63%26d?x=%2F", "/proxy/https://example.com//x", "/caf%c3%a9/"] {
        assert_eq!(get(&dir, path).await.2, format!("the app at {path}"));
    }
    // An app may read each of these as a page under `/admin`, which the redirect in front of it did not.
    for path in ["/admin/../x?y=%2F", "/admin/%2e%2E/x?y=%2F", "/admin/..\\x?y=%2F", "/./x?y=%2F"] {
        assert_eq!(get(&dir, path).await.2, "the app at /x?y=%2F", "{path}");
    }
}

#[tokio::test]
async fn a_clean_url_never_sends_a_visitor_to_another_site() {
    let dir = build(None);
    for path in ["//evil.example/index.html", "//evil.example/about.html", "/\\evil.example/index"] {
        let (status, headers, _) = get(&dir, path).await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{path}");
        let to = headers[header::LOCATION].to_str().unwrap();
        assert!(!to.starts_with("//") && !to.starts_with("/\\"), "{path} sent to {to}");
    }
    assert_eq!(get(&dir, "/about.html").await.1[header::LOCATION], "/about", "its own pages as before");
}
