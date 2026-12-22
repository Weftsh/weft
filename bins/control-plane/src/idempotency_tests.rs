//! A key names one request of one caller on one team (decision 0031): these send another under it.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_contracts::{OPERATIONS, Operation};
use weft_domain::TeamId;

use super::*;
use crate::http::router;
use crate::http::tests::{TOKEN, method, path, state};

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

#[tokio::test]
async fn a_request_that_differs_in_any_one_input_is_another_request_under_the_key() {
    let app = router(state());
    let mut replayed = Vec::new();
    for op in OPERATIONS.iter().filter(|op| method(op) != Method::GET) {
        for input in op.inputs.iter().filter(|input| !op.in_path(input.name)) {
            let (first, second) = differing_in(&app, op, input).await;
            let mismatch = second.status == StatusCode::BAD_REQUEST
                && second.body["message"].as_str().is_some_and(|said| said.contains("for another request"));
            // The control plane's own failure gives the key back, and the second request ran.
            if second.replayed || !(mismatch || first.status.is_server_error()) {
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
        tokens.push(state.accounts().issue_token(&team, &login).await.unwrap().token);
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
