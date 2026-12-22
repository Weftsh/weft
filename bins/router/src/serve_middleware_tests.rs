//! A build output's middleware (`middlewarePath`): called before the routes go on, with the request as the
//! visitor sent it, and followed as Vercel's router follows it.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use weft_domain::{
    BuildOutput, ConfigKind, DeploySpec, FileOverride, OutputRoute, RouteEntry, Service, ServiceKind,
};

use super::output_tests::{data_with, send};

/// Stands in for the function host: `_middleware` answers as Next.js middleware does, by path; `fn` says what
/// it was asked for and the greeting the middleware gave the request.
async fn function_host() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-");
        if header("x-weft-function") != "_middleware" {
            let said = format!(
                "{} from {} greeting {}",
                request.uri(),
                header("x-weft-function"),
                header("x-greeting")
            );
            return said.into_response();
        }
        let headers: Vec<(&str, &str)> = match request.uri().path() {
            "/old" => return (StatusCode::TEMPORARY_REDIRECT, [("location", "/about")]).into_response(),
            "/blocked" => {
                return (StatusCode::FORBIDDEN, [("x-middleware-ignored", "1")], "Blocked by middleware")
                    .into_response();
            }
            "/beta" => vec![
                ("x-middleware-rewrite", "http://kit.weft.test/about?from=beta"),
                ("x-from-middleware", "beta"),
            ],
            "/elsewhere" => vec![("x-middleware-rewrite", "https://evil.example/")],
            _ => vec![
                ("x-middleware-next", "1"),
                ("x-middleware-override-headers", "x-greeting,host"),
                ("x-middleware-request-x-greeting", "hello from middleware"),
                ("x-from-middleware", "next"),
                ("set-cookie", "a=1"),
                ("set-cookie", "b=2"),
            ],
        };
        let mut answer = Response::new(axum::body::Body::empty());
        for (name, value) in headers {
            answer.headers_mut().append(name, value.parse().unwrap());
        }
        answer
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A build whose middleware runs for every path but `/`, then sends what no file answers to `fn`.
fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".into());
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let middleware = RouteEntry {
        src: "^/.+$".to_owned(),
        middleware: Some("_middleware".to_owned()),
        continue_after: true,
        ..RouteEntry::default()
    };
    let rest = RouteEntry { src: "/.*".to_owned(), dest: Some("/fn".to_owned()), ..RouteEntry::default() };
    spec.output = Some(BuildOutput {
        routes: vec![
            OutputRoute::Route(middleware),
            OutputRoute::Phase("filesystem".to_owned()),
            OutputRoute::Route(rest),
        ],
        functions: vec!["fn".to_owned(), "_middleware".to_owned()],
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

async fn ask(path: &str) -> (StatusCode, axum::http::HeaderMap, String) {
    let dir = data_with(&function_host().await, &spec());
    send(&dir, "GET", path, None).await
}

#[tokio::test]
async fn goes_on_with_the_request_headers_the_middleware_sets_and_adds_its_own_to_the_answer() {
    let (status, headers, body) = ask("/blog/hello?page=2").await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::OK, "/blog/hello?page=2 from fn greeting hello from middleware")
    );
    assert_eq!(headers["x-from-middleware"], "next");
    let cookies: Vec<&str> = headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).collect();
    assert_eq!(cookies, ["a=1", "b=2"], "every cookie it sets is kept");
    assert!(headers.keys().all(|name| !name.as_str().starts_with("x-middleware-")));
}

#[tokio::test]
async fn goes_on_at_the_path_the_middleware_rewrote_to() {
    let (status, headers, body) = ask("/beta").await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>About</h1>"), "the rewritten path's file");
    assert_eq!(headers["x-from-middleware"], "beta");
}

#[tokio::test]
async fn sends_the_middlewares_own_answer_when_it_does_not_say_go_on() {
    let (status, headers, _) = ask("/old").await;
    assert_eq!((status, headers["location"].to_str().unwrap()), (StatusCode::TEMPORARY_REDIRECT, "/about"));
    let (status, headers, body) = ask("/blocked").await;
    assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, "Blocked by middleware"));
    assert!(headers.get("x-middleware-ignored").is_none(), "what steers the router stays with the router");
}

#[tokio::test]
async fn refuses_a_rewrite_to_another_site() {
    let (status, _, body) = ask("/elsewhere").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body.contains("another site"), "{body}");
}

#[tokio::test]
async fn a_visitor_cannot_skip_or_impersonate_the_middleware() {
    let dir = data_with(&function_host().await, &spec());
    let (_, _, body) = send(&dir, "GET", "/blog", Some("fn")).await;
    assert_eq!(body, "/blog from fn greeting hello from middleware", "the middleware ran all the same");
    let (_, headers, _) = send(&dir, "GET", "/old", Some("_middleware")).await;
    assert_eq!(headers["location"], "/about");
}

#[tokio::test]
async fn the_middleware_judges_every_spelling_of_a_path_as_the_path_it_is() {
    for path in ["/%62locked", "//blocked", "/./blocked", "/x/../blocked"] {
        assert_eq!(ask(path).await.0, StatusCode::FORBIDDEN, "{path}");
    }
}
