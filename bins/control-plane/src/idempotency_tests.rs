//! A key names one request of one caller on one team (decision 0031): these send another under it.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_contracts::{OPERATIONS, Operation};
use weft_domain::{BuildEnd, RevisionId, TeamId};

use super::*;
use crate::http::router;
use crate::http::tests::{TOKEN, method, path, state};
use crate::state::InMemory;
use crate::writing::writing;

struct Answer {
    status: StatusCode,
    replayed: bool,
    body: Value,
}

async fn send(app: &Router, method: Method, uri: &str, body: Option<&Value>, token: &str) -> Answer {
    keyed(app, method, uri, body, token, "k1").await
}

async fn keyed(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<&Value>,
    token: &str,
    key: &str,
) -> Answer {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(IDEMPOTENCY_KEY_HEADER, key);
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let (status, replayed) = (response.status(), response.headers().contains_key(REPLAYED_HEADER));
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    Answer { status, replayed, body: serde_json::from_slice(&bytes).unwrap_or(Value::Null) }
}

/// Sends `op` saying nothing beside its path and then, under the same key, with `input` said.
async fn differing_in(app: &Router, op: &Operation, input: &weft_contracts::Input) -> (Answer, Answer) {
    let value = if input.flag { json!(true) } else { json!("x") };
    let said = json!({input.name: value});
    let (uri, body) = if op.uses_query() {
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        (format!("{}?{}={value}", path(op), input.name), None)
    } else {
        (path(op), Some(&said))
    };
    let key = format!("{}:{}", op.id, input.name);
    let first = keyed(app, method(op), &path(op), None, TOKEN, &key).await;
    let second = keyed(app, method(op), &uri, body, TOKEN, &key).await;
    (first, second)
}

/// Every write in the contract is done here, so its key stands for the request that did it.
fn doing_everything() -> Router {
    let mut app = Router::new();
    for op in OPERATIONS.iter().filter(|op| method(op) != Method::GET) {
        let done = async || writing(async { Ok::<_, Failure>(axum::Json(json!({}))) }).await;
        let filter = axum::routing::MethodFilter::try_from(method(op)).unwrap();
        app = app.route(op.path, axum::routing::on(filter, done));
    }
    behind_the_layer(app)
}

#[tokio::test]
async fn a_request_that_differs_in_any_one_input_is_another_request_under_the_key() {
    let app = doing_everything();
    let mut replayed = Vec::new();
    for op in OPERATIONS.iter().filter(|op| method(op) != Method::GET) {
        for input in op.inputs.iter().filter(|input| !op.in_path(input.name)) {
            let (first, second) = differing_in(&app, op, input).await;
            let mismatch = second.status == StatusCode::BAD_REQUEST
                && second.body["message"].as_str().is_some_and(|said| said.contains("for another request"));
            if second.replayed || !mismatch || first.status != StatusCode::OK {
                replayed.push(format!("{} with `{}`: {} {}", op.id, input.name, second.status, second.body));
            }
        }
    }
    assert!(replayed.is_empty(), "{}", replayed.join("\n"));
}

/// One person, on two teams: a key they used for one says nothing of a request for the other.
#[tokio::test]
async fn a_member_s_key_on_one_team_answers_nothing_on_another() {
    let state = state();
    let app = router(state.clone());
    let mut tokens = Vec::new();
    for team in ["team_a", "team_b"] {
        let team = TeamId::parse(team).unwrap();
        let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
        let person = weft_testkit::github_account(&login);
        tokens.push(state.accounts().issue_token(&team, &person).await.unwrap().token);
    }
    let create = json!({"name": "shop", "repo": "acme/shop"});
    for token in &tokens {
        let made = send(&app, Method::POST, "/v1/projects", Some(&create), token).await;
        assert_eq!((made.status, made.replayed), (StatusCode::CREATED, false), "{}", made.body);
    }
    let again = send(&app, Method::POST, "/v1/projects", Some(&create), &tokens[1]).await;
    assert!(again.replayed, "the same request again is still answered once: {}", again.body);
}

#[test]
fn two_bodies_that_read_alike_once_made_text_are_two_requests() {
    let asked_with = |body: &[u8]| asked(&Request::builder().body(()).unwrap().into_parts().0, body);
    assert_ne!(asked_with(b"\xff"), asked_with(b"\xfe"));
}

/// A change of the secret key (decision 0176) in the middle of a retry: under either key while both are held, the same
/// request is answered once; one kept under a key no longer held is refused, and never runs again.
#[tokio::test]
async fn a_retry_across_a_change_of_the_secret_key_never_runs_twice() {
    let (old, new) = ("a1".repeat(32), "b2".repeat(32));
    let holding = |key: &str, before: Option<&str>| {
        let env =
            |name: &str| (name == crate::secret_keys::BEFORE).then(|| before.map(str::to_owned)).flatten();
        crate::secret_keys::SecretKeys::from_env(Some(key), env).unwrap().unwrap()
    };
    let state = state().with_secret_keys(holding(&old, None));
    let create = json!({"name": "shop", "repo": "acme/shop"});
    let made = send(&router(state.clone()), Method::POST, "/v1/projects", Some(&create), TOKEN).await;
    assert_eq!((made.status, made.replayed), (StatusCode::CREATED, false), "{}", made.body);
    let switched = router(state.clone().with_secret_keys(holding(&new, Some(&old))));
    let again = send(&switched, Method::POST, "/v1/projects", Some(&create), TOKEN).await;
    assert_eq!((again.status, again.replayed), (StatusCode::CREATED, true), "{}", again.body);
    let ended = router(state.with_secret_keys(holding(&new, None)));
    let refused = send(&ended, Method::POST, "/v1/projects", Some(&create), TOKEN).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
}

/// `shop` with three builds in production, one after the other, and whose own domain cannot be read from now on.
async fn shop_half_out_of_reach() -> (AppState<InMemory>, Router, Vec<String>) {
    let checking = crate::domain_checks::DomainChecking::new(
        MemoryResolver::default(),
        MemoryCertificates::default(),
        false,
    );
    let state = state().with_domain_checks(checking);
    let app = router(state.clone());
    let create = json!({"name": "shop", "repo": "acme/shop"});
    send(&app, Method::POST, "/v1/projects", Some(&create), TOKEN).await;
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let mut ids = Vec::new();
    for build in ["b1", "b2", "b3"] {
        let uri = "/v1/projects/shop/deployments";
        let made = keyed(&app, Method::POST, uri, None, TOKEN, build).await;
        let id = made.body["id"].as_str().unwrap().to_owned();
        let revision = RevisionId::parse(&id).unwrap();
        let deployments = state.deployments();
        deployments.finish(&project.id, &revision, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
        ids.push(id);
    }
    state.custom_domains.fail(true);
    (state, app, ids)
}

/// What production serves, once everything can be read again.
async fn production(state: &AppState<InMemory>) -> (Option<String>, usize) {
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let all = state.deployments().list(&project.id).await.unwrap();
    (all.production.map(|id| id.to_string()), all.revisions.len())
}

/// A write that is done answers that it is, whatever cannot be read about it, so the retry the guide tells an agent to
/// send is a replay: production steps back once, and one deploy builds.
#[tokio::test]
async fn a_write_that_cannot_be_read_back_is_answered_and_done_once() {
    let (state, app, ids) = shop_half_out_of_reach().await;
    let uri = "/v1/projects/shop/rollback";
    let first = keyed(&app, Method::POST, uri, None, TOKEN, "back").await;
    let again = keyed(&app, Method::POST, uri, None, TOKEN, "back").await;
    assert_eq!(production(&state).await, (Some(ids[1].clone()), 3), "{} {}", first.body, again.body);
    assert_eq!((first.status, again.status, again.replayed), (StatusCode::OK, StatusCode::OK, true));
    assert_eq!((&first.body["id"], &first.body["production"]), (&json!(ids[1]), &json!(true)));
    assert_eq!(first.body["rolled_back"], json!(true), "{}", first.body);

    let uri = "/v1/projects/shop/deployments";
    let first = keyed(&app, Method::POST, uri, None, TOKEN, "deploy").await;
    let again = keyed(&app, Method::POST, uri, None, TOKEN, "deploy").await;
    assert_eq!(production(&state).await.1, 4, "{} {}", first.body, again.body);
    assert_eq!((first.status, again.replayed), (StatusCode::ACCEPTED, true), "{}", first.body);

    let uri = "/v1/projects/shop/app-key/rotate";
    let first = keyed(&app, Method::POST, uri, None, TOKEN, "rotate").await;
    let again = keyed(&app, Method::POST, uri, None, TOKEN, "rotate").await;
    assert_eq!((first.status, again.replayed), (StatusCode::OK, true), "{}", first.body);
    assert_eq!(again.body["key"]["rotations"], json!(1), "{}", again.body);
}

/// `app` with the layer in front of it, as the operator of the first team asks.
fn behind_the_layer(app: Router) -> Router {
    app.route_layer(axum::middleware::from_fn_with_state(state(), once_per_key))
        .layer(axum::Extension(Team(TeamId::first())))
        .layer(axum::Extension(Caller::Operator))
}

/// The layer around `handler` alone, at the rollback's path.
fn only(handler: axum::routing::MethodRouter) -> Router {
    behind_the_layer(Router::new().route("/v1/projects/{name}/rollback", handler))
}

/// A handler that got as far as `wrote` and answers `code`.
async fn ends(wrote: Wrote, code: ErrorCode) -> Failure {
    match wrote {
        Wrote::Nothing => {}
        Wrote::Begun => writing(async { Err::<(), ()>(()) }).await.unwrap_err(),
        Wrote::Done => writing(async { Ok::<_, ()>(()) }).await.unwrap(),
    }
    Failure::new(code, "it did not work")
}

#[tokio::test]
async fn a_request_that_does_not_work_gives_its_key_back_only_when_it_changed_nothing() {
    use ErrorCode::{BillingRequired, Unavailable};
    let uri = "/v1/projects/shop/rollback";
    let (gone, refused) = (StatusCode::SERVICE_UNAVAILABLE, StatusCode::PAYMENT_REQUIRED);
    for (wrote, code, then, replayed) in [
        (Wrote::Nothing, Unavailable, gone, false),
        (Wrote::Begun, Unavailable, StatusCode::CONFLICT, false),
        (Wrote::Done, Unavailable, StatusCode::CONFLICT, false),
        (Wrote::Nothing, BillingRequired, refused, false),
        (Wrote::Begun, BillingRequired, refused, false),
        (Wrote::Done, BillingRequired, refused, true),
    ] {
        let app = only(axum::routing::post(move || ends(wrote, code)));
        send(&app, Method::POST, uri, None, TOKEN).await;
        let again = send(&app, Method::POST, uri, None, TOKEN).await;
        assert_eq!((again.status, again.replayed), (then, replayed), "{wrote:?} {code:?}: {}", again.body);
    }
}

#[tokio::test]
#[should_panic(expected = "projects.rollback did what must not be done twice outside `writing`")]
async fn a_handler_that_does_not_say_where_its_write_begins_is_found() {
    let app = only(axum::routing::post(|| async { StatusCode::OK }));
    send(&app, Method::POST, "/v1/projects/shop/rollback", None, TOKEN).await;
}
