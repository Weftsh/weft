//! A build that left `.vercel/output`: its own routes send each request to a file, a redirect, or a function
//! the host beside it runs, named in a header no visitor can set.

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::any;
use serde_json::json;
use tower::ServiceExt;
use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, FileOverride, OutputRoute, RouteEntry, Service, ServiceKind,
};
use weft_testkit::TempDir;

use crate::{RouterState, router};

/// Stands in for the function host: says which function it was asked for, and with which path.
pub(super) async fn function_host() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let function = request.headers().get("x-weft-function").and_then(|v| v.to_str().ok());
        format!("{} {} from {}", request.method(), request.uri(), function.unwrap_or("-"))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

fn route(src: &str, dest: Option<&str>) -> OutputRoute {
    OutputRoute::Route(RouteEntry {
        src: src.to_owned(),
        dest: dest.map(str::to_owned),
        ..RouteEntry::default()
    })
}

/// What SvelteKit's Vercel adapter leaves, as the agent saves it: a moved page, cached assets, a redirect,
/// and everything else to `fn`.
fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".to_owned());
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let redirect = RouteEntry {
        src: "^/old$".to_owned(),
        status: Some(308),
        headers: vec![("Location".to_owned(), "/".to_owned())],
        ..RouteEntry::default()
    };
    let cached = RouteEntry {
        src: "/_app/immutable/.+".to_owned(),
        headers: vec![("cache-control".to_owned(), "public, immutable".to_owned())],
        ..RouteEntry::default()
    };
    spec.output = Some(BuildOutput {
        routes: vec![
            OutputRoute::Route(redirect),
            OutputRoute::Route(cached),
            OutputRoute::Phase("filesystem".to_owned()),
            route("/.*", Some("/fn")),
        ],
        functions: vec!["fn".to_owned()],
        time_limits: std::collections::BTreeMap::new(),
        prerenders: std::collections::BTreeMap::new(),
        bun: Vec::new(),
        overrides: vec![FileOverride {
            file: "about.html".to_owned(),
            path: Some("about".to_owned()),
            content_type: None,
        }],
    });
    spec
}

fn data(upstream: &str) -> TempDir {
    data_with(upstream, &spec())
}

/// A server's data folder with one build output deployed as `spec` says, its functions at `upstream`.
pub(super) fn data_with(upstream: &str, spec: &DeploySpec) -> TempDir {
    let dir = TempDir::new("router-output");
    let routes = json!({"routes": [
        {"host": "kit.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let files = dir.path().join("builds/prj_1/rev_1/.vercel/output/static");
    std::fs::create_dir_all(files.join("_app/immutable")).unwrap();
    std::fs::write(files.join("_app/immutable/start.js"), "start()").unwrap();
    std::fs::write(files.join("about.html"), "<h1>About</h1>").unwrap();
    std::fs::write(files.join("index.html"), "<h1>Home</h1>").unwrap();
    let spec = serde_json::to_string(spec).unwrap();
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

pub(super) async fn send(
    dir: &TempDir,
    method: &str,
    path: &str,
    function: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path).header("host", "kit.weft.test");
    if let Some(function) = function {
        request = request.header("x-weft-function", function);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let response = router(std::sync::Arc::new(RouterState::new(dir.path()))).oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn serves_its_files_with_the_headers_its_routes_add() {
    let dir = data(&function_host().await);
    let (status, headers, body) = send(&dir, "GET", "/_app/immutable/start.js", None).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "start()"));
    assert_eq!(headers["cache-control"], "public, immutable");
    assert_eq!(send(&dir, "GET", "/", None).await.2, "<h1>Home</h1>");
    let (_, headers, body) = send(&dir, "GET", "/about", None).await;
    assert_eq!(body, "<h1>About</h1>");
    assert_eq!(headers["content-type"], "text/html; charset=utf-8");
}

#[tokio::test]
async fn sends_the_rest_to_its_function_with_the_path_the_visitor_asked_for() {
    let dir = data(&function_host().await);
    assert_eq!(send(&dir, "GET", "/blog/hello?page=2", None).await.2, "GET /blog/hello?page=2 from fn");
    assert_eq!(send(&dir, "POST", "/about", None).await.2, "POST /about from fn", "only GET reads a file");
}

#[tokio::test]
async fn a_visitor_cannot_name_another_function() {
    let dir = data(&function_host().await);
    assert_eq!(send(&dir, "GET", "/blog", Some("../../etc")).await.2, "GET /blog from fn");
    let (status, _, body) = send(&dir, "GET", "/about", Some("fn")).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>About</h1>"), "a file is not sent to the host");
}

#[tokio::test]
async fn follows_its_redirects() {
    let dir = data(&function_host().await);
    let (status, headers, _) = send(&dir, "GET", "/old", None).await;
    assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(headers["location"], "/");
}
