//! The demo asked over the whole router, as a browser that carries its cookie does.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use axum::{Extension, Router};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_contracts::{OPERATIONS, TEAM_HEADER, demo, openapi, uploads};
use weft_domain::Caller;

use crate::http::router;
use crate::http::tests::{TOKEN, method, state};
use crate::state::InMemory;

const HERE: &str = "http://cp.weft.test";
pub(super) const COOKIE: (&str, &str) = ("cookie", "weft_session=demo_look-around");

fn app(on: bool) -> Router {
    let mut state = state();
    state.demo.on = on;
    router(state)
}

pub(super) struct Sent {
    pub(super) status: StatusCode,
    team: Option<String>,
    retry_after: Option<u64>,
    pub(super) text: String,
    /// `text` where it is JSON.
    pub(super) body: Value,
}

/// Asks from the control plane's own pages, as a visitor at `from`.
pub(super) async fn ask(
    app: &Router,
    from: &str,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
) -> Sent {
    let mut request =
        Request::builder().method(method).uri(path).header(header::ORIGIN, HERE).body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo::<SocketAddr>(format!("{from}:4000").parse().unwrap()));
    for (name, value) in headers {
        let name: header::HeaderName = name.parse().unwrap();
        request.headers_mut().append(name, value.parse().unwrap());
    }
    let (head, body) = app.clone().oneshot(request).await.unwrap().into_parts();
    let said = |name: &str| head.headers.get(name).map(|value| value.to_str().unwrap().to_owned());
    let bytes = body.collect().await.unwrap().to_bytes();
    Sent {
        status: head.status,
        team: said(TEAM_HEADER),
        retry_after: said("retry-after").map(|wait| wait.parse().unwrap()),
        text: String::from_utf8(bytes.to_vec()).unwrap(),
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

#[tokio::test]
async fn says_it_is_the_demo_and_nobody_in_particular() {
    // What a hosted control plane has, which would say `bills` and `mails` of any team of its own.
    let mut state = state().with_mailer(weft_adapter_fakes::MemoryMailer::default()).with_stripe(
        std::sync::Arc::new(weft_adapter_fakes::FakeStripe::default()),
        "whsec",
        weft_adapter_fakes::PLAN_PRICE,
    );
    state.demo.on = true;
    let sent = ask(&router(state), "203.0.113.1", Method::GET, "/v1/me", &[COOKIE]).await;
    assert_eq!((sent.status, sent.team.as_deref()), (StatusCode::OK, Some("demo")));
    let who =
        json!({"operator": false, "team": "demo", "apps_domain": "weft-demo.example", "demo": demo::SAID});
    assert_eq!(sent.body, who);
}

#[tokio::test]
async fn answers_what_the_contract_lists_and_refuses_every_other_operation() {
    let (app, document) = (app(true), openapi::document());
    for (nth, op) in (0_u16..).zip(OPERATIONS) {
        let path = op.path.replace(['{', '}'], "");
        // Each from an address of its own: the limit on one address then holds however many operations there are.
        let [high, low] = nth.to_be_bytes();
        let sent = ask(&app, &format!("198.18.{high}.{low}"), method(op), &path, &[COOKIE]).await;
        assert_eq!(sent.team.as_deref(), Some("demo"), "{}", op.id);
        if let Err(why) = openapi::answer_fits(&document, op.id, sent.status.as_u16(), &sent.body) {
            panic!("{}: {why}: {}", op.id, sent.body);
        }
        if demo::answers(op) {
            // Asked above for a project and a deployment there are not; here for two that there are.
            let path = op.path.replace("{name}", "shop").replace("{id}", "rev_demoshop2");
            let sent = ask(&app, "203.0.113.2", method(op), &path, &[COOKIE]).await;
            assert_eq!(sent.status, StatusCode::OK, "{} is listed: {}", op.id, sent.body);
            continue;
        }
        assert_eq!(sent.status, StatusCode::FORBIDDEN, "{} is not listed: {}", op.id, sent.body);
        let why = sent.body["message"].as_str().unwrap();
        for said in ["Weft's demo", op.summary, "http://cp.weft.test/v1/auth/github"] {
            assert!(why.contains(said), "{} does not say {said:?}: {why}", op.id);
        }
    }
}

#[tokio::test]
async fn is_nobody_where_the_operator_did_not_turn_it_on() {
    let sent = ask(&app(false), "203.0.113.1", Method::GET, "/v1/me", &[COOKIE]).await;
    assert_eq!((sent.status, sent.team), (StatusCode::UNAUTHORIZED, None), "{}", sent.body);
    let over = ("cookie", "weft_session=wbt_over");
    let as_any_other = ask(&app(false), "203.0.113.1", Method::GET, "/v1/me", &[over]).await;
    assert_eq!(sent.body, as_any_other.body);
}

/// What takes a session and is no operation: with the demo's, each answers as it does with none.
#[tokio::test]
async fn is_nobody_on_the_routes_beside_the_operations() {
    let app = app(true);
    let archive = uploads::SEND_ROUTE.1.replace(['{', '}'], "");
    let to_github = StatusCode::SEE_OTHER;
    for (method, path, answered) in [
        (Method::PUT, archive.as_str(), StatusCode::UNAUTHORIZED),
        (Method::POST, "/v1/feedback", StatusCode::UNAUTHORIZED),
        (Method::GET, "/v1/auth/join", to_github),
        (Method::GET, "/v1/auth/cli?port=50123&state=abcdef0123456789abcdef", to_github),
    ] {
        let demo = ask(&app, "203.0.113.1", method.clone(), path, &[COOKIE]).await;
        let nobody = ask(&app, "203.0.113.1", method.clone(), path, &[]).await;
        assert_eq!((demo.status, demo.team), (answered, None), "{method} {path}: {}", demo.body);
        assert_eq!((demo.status, demo.body), (nobody.status, nobody.body), "{method} {path}");
    }
}

/// The hold behind the answer: were the demo's caller ever let past the token check, no handler would hear of it.
#[tokio::test]
async fn is_refused_in_front_of_every_handler_should_it_come_that_far() {
    let mut state = state();
    state.demo.on = true;
    let scopes = from_fn_with_state(state.clone(), crate::scopes::hold_agents_to_their_scope::<InMemory>);
    let app = Router::new()
        .route("/v1/me", get(|| async { "reached" }))
        .route_layer(scopes)
        .layer(Extension(Caller::Demo))
        .with_state(state);
    let sent = ask(&app, "203.0.113.1", Method::GET, "/v1/me", &[COOKIE]).await;
    assert_eq!((sent.status, &sent.body["message"]), (StatusCode::FORBIDDEN, &json!(super::NO_FURTHER)));
}

#[tokio::test]
async fn a_bearer_token_wins_over_the_demos_cookie() {
    let app = app(true);
    let bearer = format!("Bearer {TOKEN}");
    let operator =
        ask(&app, "203.0.113.1", Method::GET, "/v1/me", &[COOKIE, ("authorization", &bearer)]).await;
    assert_eq!((operator.status, &operator.body["operator"]), (StatusCode::OK, &json!(true)));
    let wrong =
        ask(&app, "203.0.113.1", Method::GET, "/v1/me", &[COOKIE, ("authorization", "Bearer x")]).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED, "{}", wrong.body);
}

#[tokio::test]
async fn holds_each_address_to_three_hundred_a_minute_and_nobody_to_anothers() {
    let mut state = state();
    state.demo.on = true;
    // A team's limit, which all of the demo's visitors would share, is not asked.
    state.abuse.api.team = Some(weft_domain::RateLimit::new(1, 60).unwrap());
    state.abuse.api.caller = state.abuse.api.team;
    let app = router(state);
    for nth in 1..=300 {
        // What it refuses counts as what it answers does.
        let path = if nth % 2 == 0 { "/v1/me" } else { "/v1/projects" };
        let sent = ask(&app, "203.0.113.1", Method::GET, path, &[COOKIE]).await;
        assert_ne!(sent.status, StatusCode::TOO_MANY_REQUESTS, "request {nth}: {}", sent.body);
    }
    let over = ask(&app, "203.0.113.1", Method::GET, "/v1/me", &[COOKIE]).await;
    assert_eq!((over.status, over.retry_after), (StatusCode::TOO_MANY_REQUESTS, Some(1)), "{}", over.body);
    assert_eq!(over.body["code"], "rate_limited");
    let another = ask(&app, "203.0.113.2", Method::GET, "/v1/me", &[COOKIE]).await;
    assert_eq!(another.status, StatusCode::OK, "{}", another.body);
}
