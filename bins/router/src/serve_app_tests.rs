//! A build that is an app: the router passes what its files do not answer to the app, where the agent
//! says it listens.

use std::time::Duration;

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, Version};
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::{RouterState, router};

/// An app that answers with what it was asked: method, path, query, body and some headers.
async fn echo_app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let (parts, body) = request.into_parts();
        let header =
            |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        let seen = [
            parts.method.to_string(),
            parts.uri.to_string(),
            body,
            header("host"),
            header("x-forwarded-host"),
            header("x-secret-hop"),
        ];
        ([("x-app", "yes"), ("connection", "x-app-hop"), ("x-app-hop", "leaks")], seen.join(" | "))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A data directory with one app build (a Procfile web process and its source, no output directory) and,
/// when given, where the app listens.
fn data(upstream: Option<&str>, output_directory: Option<&str>) -> TempDir {
    let dir = TempDir::new("router-app");
    let routes = json!({"routes": [
        {"host": "api.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let checkout = dir.path().join("builds/prj_1/rev_1");
    std::fs::create_dir_all(checkout.join("public")).unwrap();
    std::fs::write(checkout.join("server.py"), "SECRET = 'source code'").unwrap();
    std::fs::write(checkout.join("public/logo.svg"), "<svg/>").unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": output_directory, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [
            {"source": "/old", "destination": "/new", "status": 308, "when": {"has": [], "missing": []}},
            {"source": "/go", "destination": "$SITE/go", "status": 307, "when": {"has": [], "missing": []}, "env": ["SITE"]}
        ],
        "rewrites": [
            {"source": "/v1/:path*", "destination": "/api/:path*?from=v1", "when": {"has": [], "missing": []}},
            {"source": "/t/:id", "destination": "/item?tab=info#top", "when": {"has": [], "missing": []}},
            {"source": "/env/:p", "destination": "/$SECTION/:p", "when": {"has": [], "missing": []}, "env": ["SECTION"]}
        ],
        "headers": [{"source": "/(.*)", "headers": [["X-Frame-Options", "DENY"]], "when": {"has": [], "missing": []}}],
        "url_style": {"clean_urls": false, "trailing_slash": null},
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

async fn send(dir: &TempDir, request: Request) -> (StatusCode, HeaderMap, String) {
    answer(RouterState::new(dir.path()), request).await
}

/// What `state`'s router answers `request`.
async fn answer(state: RouterState, request: Request) -> (StatusCode, HeaderMap, String) {
    answer_of(&std::sync::Arc::new(state), request).await
}

/// The same of one that is asked more than once.
async fn answer_of(state: &std::sync::Arc<RouterState>, request: Request) -> (StatusCode, HeaderMap, String) {
    let response = router(std::sync::Arc::clone(state)).oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

fn request(method: &str, path: &str, body: &str) -> Request {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", "api.weft.test")
        .header("connection", "x-secret-hop")
        .header("x-secret-hop", "for the router only")
        .body(axum::body::Body::from(body.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn passes_every_method_to_the_app_with_the_visitors_host() {
    let dir = data(Some(&echo_app().await), None);
    let (status, headers, body) = send(&dir, request("POST", "/orders?id=7", "{\"qty\":2}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "POST | /orders?id=7 | {\"qty\":2} | api.weft.test | api.weft.test | -");
    assert_eq!(headers["x-app"], "yes");
    assert_eq!(headers["x-frame-options"], "DENY", "the deploy's headers apply to the app's answers");
    assert!(headers.get("x-app-hop").is_none(), "a hop-by-hop header the app named came back");
}

#[tokio::test]
async fn follows_the_deploys_routes_before_the_app() {
    let dir = data(Some(&echo_app().await), None);
    let (status, headers, _) = send(&dir, request("GET", "/old", "")).await;
    assert_eq!((status, headers["location"].to_str().unwrap()), (StatusCode::PERMANENT_REDIRECT, "/new"));
    let (_, _, body) = send(&dir, request("GET", "/v1/users", "")).await;
    assert!(body.starts_with("GET | /api/users?from=v1 |"), "{body}");
    // The visitor's query goes over the destination's (decision 0153).
    let (_, _, body) = send(&dir, request("GET", "/v1/users?page=2", "")).await;
    assert!(body.starts_with("GET | /api/users?from=v1&page=2 |"), "{body}");
    let (_, _, body) = send(&dir, request("GET", "/v1/users?from=me&page=2", "")).await;
    assert!(body.starts_with("GET | /api/users?from=me&page=2 |"), "{body}");
    // A request carries no fragment, so the destination's is left out before the visitor's query joins it.
    let (_, _, body) = send(&dir, request("GET", "/t/7?tab=x", "")).await;
    assert!(body.starts_with("GET | /item?id=7&tab=x |"), "{body}");
}

#[tokio::test]
async fn fills_the_variables_a_route_lists_from_what_its_agent_kept() {
    let dir = data(Some(&echo_app().await), None);
    let (_, _, body) = send(&dir, request("GET", "/env/x", "")).await;
    assert!(body.starts_with("GET | /$SECTION/x |"), "nothing kept, nothing filled: {body}");
    let kept = r#"{"SECTION": "docs", "SITE": "https://example.org"}"#;
    std::fs::write(dir.path().join("builds/prj_1/rev_1.route-env.json"), kept).unwrap();
    let (_, _, body) = send(&dir, request("GET", "/env/x", "")).await;
    assert!(body.starts_with("GET | /docs/x |"), "{body}");
    let (status, headers, _) = send(&dir, request("GET", "/go", "")).await;
    let location = headers["location"].to_str().unwrap();
    assert_eq!((status, location), (StatusCode::TEMPORARY_REDIRECT, "https://example.org/go"));
}

/// What it cannot read may be a key the route adds, and the app would be asked without it.
#[tokio::test]
async fn sends_nothing_on_while_a_routes_variables_cannot_be_read_and_fills_them_once_they_can() {
    let dir = data(Some(&echo_app().await), None);
    let kept = dir.path().join("builds/prj_1/rev_1.route-env.json");
    // A link that points to itself: there, and no read of it works, for root neither.
    std::os::unix::fs::symlink(&kept, &kept).unwrap();
    let state = std::sync::Arc::new(RouterState::new(dir.path()));
    let (status, headers, body) = answer_of(&state, request("GET", "/env/x", "")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body, "This app is not ready on this server yet. Try again in a moment.\n");
    assert!(headers.get("x-app").is_none(), "the app was asked");
    std::fs::remove_file(&kept).unwrap();
    std::fs::write(&kept, r#"{"SECTION": "docs"}"#).unwrap();
    let (_, _, body) = answer_of(&state, request("GET", "/env/x", "")).await;
    assert!(body.starts_with("GET | /docs/x |"), "{body}");
}

#[tokio::test]
async fn never_serves_an_apps_source_as_files() {
    let dir = data(Some(&echo_app().await), None);
    let (_, _, body) = send(&dir, request("GET", "/server.py", "")).await;
    assert!(body.starts_with("GET | /server.py |"), "{body}");
    assert!(!body.contains("source code"));
}

#[tokio::test]
async fn serves_an_apps_built_files_and_passes_the_rest_on() {
    let dir = data(Some(&echo_app().await), Some("public"));
    assert_eq!(send(&dir, request("GET", "/logo.svg", "")).await.2, "<svg/>");
    assert!(send(&dir, request("GET", "/api", "")).await.2.starts_with("GET | /api |"));
}

/// Waits short enough for a test: a browser's page after 100 ms, anything else told to try again after 300 ms.
fn short_waits(dir: &TempDir) -> RouterState {
    RouterState::new(dir.path()).with_wake_waits(Duration::from_millis(100), Duration::from_millis(300))
}

#[tokio::test]
async fn says_an_app_is_starting_when_it_does_not_listen_in_time() {
    let dir = data(None, None);
    let (status, headers, body) = answer(short_waits(&dir), request("GET", "/", "")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers["retry-after"], "2");
    assert!(body.contains("starting"));
    let mut page = request("GET", "/", "");
    page.headers_mut().insert("accept", "text/html".parse().unwrap());
    let (status, headers, body) = answer(short_waits(&dir), page).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(headers["content-type"].to_str().unwrap().starts_with("text/html"));
    assert!(body.contains("Starting api.weft.test") && body.contains("http-equiv=\"refresh\""), "{body}");
}

/// The server restarted and its apps with it: the agent sends the router none of them until each listens again, and
/// a request meanwhile waits for its app rather than being refused.
#[tokio::test]
async fn holds_a_request_until_its_app_listens() {
    let dir = data(None, None);
    let held = tokio::spawn(answer(RouterState::new(dir.path()), request("GET", "/orders", "")));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held.is_finished(), "answered before the app listened");
    let upstreams = json!({"upstreams": {"prj_1/rev_1": echo_app().await}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    let (status, _, body) = held.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert!(body.starts_with("GET | /orders |"), "{body}");
}

/// An uptime check says how the app is now (decision 0055): it is never held for an app that is not running.
#[tokio::test]
async fn tells_an_uptime_check_at_once_that_the_app_is_not_running() {
    let dir = data(None, None);
    let mut check = request("GET", "/", "");
    check.headers_mut().insert("user-agent", weft_domain::UPTIME_USER_AGENT.parse().unwrap());
    let answered = Limit::of(Duration::from_secs(5)).wait_for(send(&dir, check)).await;
    assert_eq!(answered.expect("held an uptime check").0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn says_an_app_is_not_answering_when_nothing_listens_where_it_should() {
    let closed = weft_testkit::closed_port();
    let dir = data(Some(&closed.address().to_string()), None);
    let (status, _, body) = send(&dir, request("GET", "/", "")).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body.contains("not answering"));
}

#[tokio::test]
async fn an_app_that_did_not_answer_is_a_warning_with_the_host_and_the_app_in_fields_alone() {
    let closed = weft_testkit::closed_port();
    let at = closed.address().to_string();
    let dir = data(Some(&at), None);
    let mut asked = request("GET", "/", "");
    let visitor: std::net::SocketAddr = "203.0.113.9:4000".parse().unwrap();
    asked.extensions_mut().insert(axum::extract::ConnectInfo(visitor));

    let ((status, ..), lines) = weft_testkit::traced::traced_through(send(&dir, asked)).await;

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let ours: Vec<_> = lines.iter().filter(|line| line.target.starts_with("weft")).collect();
    let [line] = ours.as_slice() else { panic!("one line: {lines:?}") };
    assert_eq!((line.level.as_str(), line.message()), ("WARN", "an app did not answer"));
    let field = |name: &str| line.fields.get(name).map(String::as_str);
    assert_eq!(field("host"), Some("api.weft.test"));
    assert_eq!((field("project"), field("revision")), (Some("prj_1"), Some("rev_1")));
    assert_eq!(field("at"), Some(at.as_str()));
    assert!(field("error").is_some_and(|error| error.contains("refused")), "{line:?}");
    for private in ["api.weft.test", "203.0.113.9"] {
        assert!(!line.message().contains(private), "{private} is in the message");
    }
}

#[tokio::test]
async fn answers_in_the_visitors_http_version_whatever_the_app_speaks() {
    use std::io::{Read, Write};
    // An app that answers in HTTP/1.0, as Python's http.server does.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = socket.read(&mut request).unwrap();
        socket.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nhello").unwrap();
    });
    let dir = data(Some(&address), None);
    let response = router(std::sync::Arc::new(RouterState::new(dir.path())))
        .oneshot(request("GET", "/", ""))
        .await
        .unwrap();
    assert_eq!(response.version(), Version::HTTP_11);
    assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "hello");
}

/// An app its server stopped for filling the disk (decision 0185) is answered 503 with why, a visitor and an uptime
/// check alike, and never sent its request, though its address is still listed.
#[tokio::test]
async fn answers_for_an_app_stopped_for_filling_its_disk_and_never_reaches_it() {
    let dir = data(Some(&echo_app().await), None);
    let upstreams: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("upstreams.json")).unwrap()).unwrap();
    let mut stopped = upstreams;
    stopped["filled_disk"] = json!(["prj_1/rev_1"]);
    std::fs::write(dir.path().join("upstreams.json"), stopped.to_string()).unwrap();
    let (status, headers, body) = send(&dir, request("GET", "/orders", "")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body, "This app was stopped: it was filling its server's disk.\n");
    assert_eq!(headers["cache-control"], "no-store");
    assert!(headers.get("retry-after").is_none(), "nothing starts it again but a deploy");
    let mut check = request("GET", "/", "");
    check.headers_mut().insert("user-agent", weft_domain::UPTIME_USER_AGENT.parse().unwrap());
    assert_eq!(send(&dir, check).await.0, StatusCode::SERVICE_UNAVAILABLE);
}
