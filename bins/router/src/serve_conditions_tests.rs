//! A build output route's `has` and `missing` (decision 0150): a route matches only a request that holds what it
//! must and lacks what it must not, read from the request the visitor sent, but never from what the router itself
//! puts on it.

use axum::extract::Request;
use axum::http::StatusCode;
use tower::ServiceExt;
use weft_domain::{
    BuildOutput, ConditionField, ConditionValue, ConfigKind, DeploySpec, OutputCondition, OutputRoute,
    RouteEntry, Service, ServiceKind,
};
use weft_testkit::TempDir;

use super::output_tests::{data_with, function_host};
use crate::{RouterState, router};

fn condition(field: ConditionField, key: Option<&str>, value: Option<&str>) -> OutputCondition {
    let value = value.map(|v| ConditionValue::Pattern(v.to_owned()));
    OutputCondition { field, key: key.map(str::to_owned), value }
}

fn to(src: &str, dest: &str) -> RouteEntry {
    RouteEntry { src: src.to_owned(), dest: Some(dest.to_owned()), ..RouteEntry::default() }
}

/// Next.js's flight data for a request with its `rsc` header, a page per site by the host, members' pages refused
/// with no session, two routes no visitor should reach, and everything else to `fn`.
fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.build.output_directory = Some(".vercel/output/static".to_owned());
    let command = "node .weft/function-host.mjs".to_owned();
    spec.services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
    let header = |key| vec![condition(ConditionField::Header, Some(key), None)];
    let routes = vec![
        RouteEntry { has: header("x-weft-function"), ..to("/.*", "/forged") },
        RouteEntry { has: header("x-weft-identity"), ..to("/.*", "/forged") },
        RouteEntry { has: header("rsc"), ..to("^/(.*)$", "/flight") },
        RouteEntry {
            has: vec![condition(ConditionField::Host, None, Some(r"(?<site>[a-z]+)\.weft\.test"))],
            ..to("^/site$", "/sites-$site")
        },
        RouteEntry {
            missing: vec![condition(ConditionField::Cookie, Some("session"), Some("[a-z0-9]+"))],
            status: Some(403),
            ..RouteEntry { src: "^/members$".to_owned(), ..RouteEntry::default() }
        },
        to("/.*", "/fn"),
    ];
    let functions = ["forged", "flight", "sites-kit", "fn"].map(str::to_owned).to_vec();
    spec.output = Some(BuildOutput {
        routes: routes.into_iter().map(OutputRoute::Route).collect(),
        functions,
        ..BuildOutput::default()
    });
    spec
}

async fn send(dir: &TempDir, path: &str, headers: &[(&str, &str)]) -> (StatusCode, String) {
    let mut request = Request::builder().uri(path).header("host", "kit.weft.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let response = router(std::sync::Arc::new(RouterState::new(dir.path()))).oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn a_route_matches_only_a_request_that_holds_what_it_asks_for() {
    let dir = data_with(&function_host().await, &spec());
    assert_eq!(send(&dir, "/about", &[("rsc", "1")]).await.1, "GET /about from flight");
    assert_eq!(send(&dir, "/about", &[]).await.1, "GET /about from fn");
    assert_eq!(
        send(&dir, "/site", &[]).await.1,
        "GET /site from sites-kit",
        "the host's name fills the route"
    );
    assert_eq!(send(&dir, "/members", &[]).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        send(&dir, "/members", &[("cookie", "theme=dark; session=abc123")]).await.1,
        "GET /members from fn"
    );
    assert_eq!(send(&dir, "/members", &[("cookie", "session=NOT-OURS")]).await.0, StatusCode::FORBIDDEN);
}

/// A visitor's own copies are taken off before the walk, and the headers the conditions read leave them out besides
/// (`seen_headers`), so a route a deploy guards with them is out of a visitor's reach either way.
#[tokio::test]
async fn a_visitor_never_meets_a_condition_on_the_routers_own_headers() {
    let dir = data_with(&function_host().await, &spec());
    let forged = [("x-weft-function", "fn"), ("x-weft-identity", "a.forged.token")];
    assert_eq!(send(&dir, "/about", &forged).await.1, "GET /about from fn");
}
