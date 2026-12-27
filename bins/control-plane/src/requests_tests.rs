//! Each request's id, on the lines written for it, on what it leaves running, and on what error tracking is told.

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;
use weft_domain::Captured;
use weft_testkit::{TracedEvent, traced};

use crate::http::router;
use crate::http::tests::{TOKEN, state};
use crate::{AppState, InMemory};

/// What `app` answers `request`, and every line it wrote, those of its tasks on the side included.
fn asked(app: Router, request: Request<Body>) -> (StatusCode, Vec<TracedEvent>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    traced(|| {
        runtime.block_on(async {
            let status = app.oneshot(request).await.unwrap().status();
            for _ in 0..50 {
                tokio::task::yield_now().await;
            }
            status
        })
    })
}

fn errors(lines: &[TracedEvent]) -> Vec<&TracedEvent> {
    lines.iter().filter(|line| line.level == "ERROR").collect()
}

/// The one line at `error`, and the id of its request.
fn failed(lines: &[TracedEvent]) -> (&TracedEvent, String) {
    let errors = errors(lines);
    let [line] = errors.as_slice() else { panic!("one line at error: {lines:?}") };
    (line, id(line))
}

fn id(line: &TracedEvent) -> String {
    let requests: Vec<_> = line.spans.iter().filter(|span| span.name == "request").collect();
    let [request] = requests.as_slice() else { panic!("in one request: {line:?}") };
    request.fields["id"].clone()
}

fn exceptions(analytics: &RecordingAnalytics) -> Vec<Captured> {
    analytics.captured().into_iter().filter(|event| event.event == "$exception").collect()
}

fn ask(method: &str, path: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-request-id", "req_chosen")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

/// A control plane with the project `shop`, whose store of domains does not answer.
fn without_domains() -> AppState<InMemory> {
    let state = state();
    let made = ask("POST", "/v1/projects", &json!({ "name": "shop", "repo": "acme/shop" }).to_string());
    assert!(asked(router(state.clone()), made).0.is_success());
    state.custom_domains.fail(true);
    state
}

const DOMAINS: &str = "/v1/projects/shop/domains";
const WHY: &str = "the fake domains were told to fail";

#[test]
fn a_store_that_fails_is_one_line_and_one_exception_with_the_same_id() {
    let analytics = RecordingAnalytics::default();
    let app = router(without_domains().with_analytics(analytics.clone()));
    let (status, lines) = asked(app, ask("GET", DOMAINS, ""));
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (line, id) = failed(&lines);
    assert!(id.starts_with("req_") && id != "req_chosen", "{id}");
    assert_eq!(
        line.span("request").unwrap().fields,
        BTreeMap::from([("id".to_owned(), id.clone()), ("method".to_owned(), "GET".to_owned()),])
    );
    assert_eq!(line.fields["route"], "/v1/projects/{name}/domains");
    assert_eq!(line.fields["status"], "503");
    assert!(line.fields["error"].contains(WHY), "{line:?}");
    let sent = exceptions(&analytics);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].properties["request_id"].as_str(), id);
    assert!(!format!("{sent:?}").contains(WHY), "{sent:?}");
}

#[test]
fn the_line_is_written_without_a_key_and_past_the_quota_of_exceptions() {
    let (_, lines) = asked(router(without_domains()), ask("GET", DOMAINS, ""));
    failed(&lines);

    let analytics = RecordingAnalytics::default();
    let app = router(without_domains().with_analytics(analytics.clone()));
    let ids: std::collections::BTreeSet<String> =
        (0..70).map(|_| failed(&asked(app.clone(), ask("GET", DOMAINS, "")).1).1).collect();
    assert_eq!(ids.len(), 70, "each request has an id of its own");
    assert_eq!(exceptions(&analytics).len(), 60);
}

#[test]
fn an_answer_under_500_writes_no_such_line() {
    for path in ["/healthz", "/v1/projects/none/domains", "/v1/no-such-thing"] {
        let (status, lines) = asked(router(state()), ask("GET", path, ""));
        assert!(!status.is_server_error(), "{path}: {status}");
        assert!(errors(&lines).is_empty(), "{path}: {lines:?}");
    }
}

/// These answer 503 themselves, with no `Failure` to hand its words on.
#[test]
fn a_page_that_answers_503_itself_says_why_in_the_line() {
    let mut state = without_domains();
    state.open_sign_up = true;
    let user = weft_domain::GitHubUser {
        id: 7,
        login: weft_domain::GitHubLogin::parse("octocat").unwrap(),
        name: None,
        orgs: Default::default(),
        teams: Default::default(),
        admin_of: Default::default(),
        created_at: None,
    };
    let session = weft_testkit::block_on(state.accounts().sign_in(user)).unwrap();
    state.accounts.fail();
    let app = router(state);
    let form = "application/x-www-form-urlencoded";
    let accounts = "the fake accounts were told to fail";
    for (method, path, kind, body, why) in [
        ("POST", "/report", form, "address=https%3A%2F%2Fwww.shop.example&reason=phishing", WHY),
        ("POST", "/v1/auth/sign-out", form, "", accounts),
        ("GET", "/v1/auth/join", form, "", accounts),
        ("POST", "/v1/auth/cli", form, "port=4000&state=0123456789abcdef", accounts),
        ("POST", "/v1/feedback", "application/json", r#"{"message":"hi","category":"idea"}"#, accounts),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, format!("weft_session={session}"))
            .header(header::HOST, "cp.weft.test")
            .header(header::ORIGIN, "http://cp.weft.test")
            .header(header::CONTENT_TYPE, kind)
            .body(Body::from(body))
            .unwrap();
        let (status, lines) = asked(app.clone(), request);
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        let (line, _) = failed(&lines);
        assert_eq!(line.fields["route"], path);
        assert!(line.fields["error"].contains(why), "{path}: {line:?}");
    }
}

#[test]
fn what_a_request_leaves_on_the_side_keeps_its_id() {
    let state = state();
    let app = Router::new()
        .route(
            "/",
            get(|| async {
                tracing::info!("asked");
                crate::loops::aside(async { tracing::info!("on the side") });
            }),
        )
        .layer(axum::middleware::from_fn_with_state(state, super::in_its_span::<InMemory>));
    let (_, lines) = asked(app, Request::builder().uri("/").body(Body::empty()).unwrap());
    assert_eq!(lines.iter().map(TracedEvent::message).collect::<Vec<_>>(), ["asked", "on the side"]);
    assert_eq!(id(&lines[0]), id(&lines[1]));
}

/// The call is answered 200 with the API's refusal in it, and the API's own answer is the one that failed.
#[test]
fn a_call_mcp_passes_on_keeps_the_id_of_the_request_it_came_in() {
    let analytics = RecordingAnalytics::default();
    let app = router(without_domains().with_analytics(analytics.clone()));
    let call = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "list_domains", "arguments": { "name": "shop" } },
    });
    let (status, lines) = asked(app, ask("POST", "/v1/mcp", &call.to_string()));
    assert_eq!(status, StatusCode::OK);
    let (line, id) = failed(&lines);
    assert_eq!(line.span("request").unwrap().fields["method"], "POST", "the request that came in");
    assert_eq!(line.fields["route"], "/v1/projects/{name}/domains");
    assert_eq!(exceptions(&analytics)[0].properties["request_id"].as_str(), id);
}
