//! Each caller of the API held to its rate (decision 0184): the floods a caller could send, and who is answered
//! meanwhile.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_domain::{RateLimit, ServerId, TeamId};

use super::super::router;
use super::super::tests::{AGENT_TOKEN, State, TOKEN, call, held_to_the_document, state};
use crate::api_limits::ApiLimits;

fn rate(requests: u32, seconds: u64) -> Option<RateLimit> {
    Some(RateLimit::new(requests, seconds).unwrap())
}

/// A control plane holding callers to `limits`, on a clock the test moves, with the project `shop`.
async fn held_to(limits: ApiLimits) -> (axum::Router, State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    state.abuse.api = limits;
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    (app, state, clock)
}

async fn member_of(state: &State, team: &str, login: &str) -> String {
    let team = TeamId::parse(team).unwrap();
    let (login, _) = state.accounts().add_member(&team, login).await.unwrap();
    state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token
}

/// A request as `token`: its status, its `Retry-After` and its answer.
async fn send(app: &axum::Router, method: Method, path: &str, body: Option<Value>, token: &str) -> Answer {
    let request = Request::builder()
        .method(method.clone())
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json");
    let body = body.map_or_else(Body::empty, |json| Body::from(json.to_string()));
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let retry_after =
        response.headers().get(header::RETRY_AFTER).map(|value| value.to_str().unwrap().to_owned());
    let answer: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
        .unwrap_or(Value::Null);
    held_to_the_document(&method, path, status, &answer);
    Answer { status, retry_after, said: answer["message"].as_str().unwrap_or_default().to_owned() }
}

#[derive(Debug)]
struct Answer {
    status: StatusCode,
    retry_after: Option<String>,
    said: String,
}

async fn read(app: &axum::Router, token: &str) -> Answer {
    send(app, Method::GET, "/v1/projects", None, token).await
}

#[tokio::test]
async fn a_member_past_their_rate_is_told_to_wait_and_their_request_is_not_run_while_others_are_answered() {
    let limits = ApiLimits { caller: rate(3, 60), team: None, app: None, server: None };
    let (app, state, _) = held_to(limits).await;
    let ada = member_of(&state, "team_default", "ada").await;
    let grace = member_of(&state, "team_default", "grace").await;
    for _ in 0..3 {
        assert_eq!(read(&app, &ada).await.status, StatusCode::OK);
    }
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    let refused = send(&app, Method::POST, "/v1/projects", Some(blog), &ada).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS, "{refused:?}");
    assert_eq!(refused.retry_after.as_deref(), Some("20"), "one request each 20 s");
    assert_eq!(
        refused.said,
        "too many requests from ada: the API takes 3 a minute from each person and agent token (decision 0184): try \
         again in 20 seconds"
    );
    let (status, _) = call(&app, Method::GET, "/v1/projects/blog", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a refused request is never run");
    assert_eq!(read(&app, &grace).await.status, StatusCode::OK, "another member is answered");
    for _ in 0..20 {
        assert_eq!(read(&app, TOKEN).await.status, StatusCode::OK, "the operator is never counted");
    }
}

#[tokio::test]
async fn a_caller_held_back_is_answered_again_once_its_time_has_come() {
    let limits = ApiLimits { caller: rate(2, 60), team: None, app: None, server: None };
    let (app, state, clock) = held_to(limits).await;
    let ada = member_of(&state, "team_default", "ada").await;
    read(&app, &ada).await;
    read(&app, &ada).await;
    assert_eq!(read(&app, &ada).await.retry_after.as_deref(), Some("30"));
    clock.advance(Duration::from_secs(29));
    assert_eq!(read(&app, &ada).await.retry_after.as_deref(), Some("1"), "rounded up, never to nothing");
    clock.advance(Duration::from_secs(1));
    assert_eq!(read(&app, &ada).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_teams_people_and_agent_tokens_are_held_together_and_its_apps_and_other_teams_are_not() {
    let limits = ApiLimits { caller: None, team: rate(4, 60), app: None, server: None };
    let (app, state, _) = held_to(limits).await;
    let ada = member_of(&state, "team_default", "ada").await;
    let made = json!({"name": "claude", "project": "shop"});
    let (_, made) = call(&app, Method::POST, "/v1/tokens", Some(made), Some(TOKEN)).await;
    let claude = made["token"].as_str().unwrap().to_owned();
    for token in [&ada, &claude, &ada, &claude] {
        assert_eq!(send(&app, Method::GET, "/v1/projects/shop", None, token).await.status, StatusCode::OK);
    }
    let refused = send(&app, Method::GET, "/v1/projects/shop", None, &claude).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        refused.said.contains("from team_default's people and agent tokens together"),
        "{}",
        refused.said
    );
    assert_eq!(read(&app, &ada).await.status, StatusCode::TOO_MANY_REQUESTS, "the team's share is spent");
    let theirs = member_of(&state, "team_other", "octocat").await;
    assert_eq!(read(&app, &theirs).await.status, StatusCode::OK, "another team is counted apart");
    let (_, env) = super::super::app_key_tests::claimed_env_in(state.clone(), "main").await;
    let app_key = super::super::app_key_tests::key_in(&env);
    let apps = send(&app, Method::POST, "/v1/projects/shop/jobs", Some(email()), &app_key).await;
    assert_eq!(apps.status, StatusCode::OK, "an app is not counted in its team's share: {apps:?}");
}

/// A background job an app queues.
fn email() -> Value {
    json!({"path": "/api/email"})
}

#[tokio::test]
async fn an_apps_own_key_is_held_to_the_apps_limit_and_not_to_a_persons() {
    let limits = ApiLimits { caller: rate(1, 60), team: None, app: rate(2, 60), server: None };
    let (app, state, _) = held_to(limits).await;
    let (_, env) = super::super::app_key_tests::claimed_env_in(state.clone(), "main").await;
    let key = super::super::app_key_tests::key_in(&env);
    for _ in 0..2 {
        let answered = send(&app, Method::POST, "/v1/projects/shop/jobs", Some(email()), &key).await;
        assert_eq!(answered.status, StatusCode::OK, "past a person's limit, within the apps': {answered:?}");
    }
    let refused = send(&app, Method::POST, "/v1/projects/shop/jobs", Some(email()), &key).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS, "{refused:?}");
    assert_eq!(refused.retry_after.as_deref(), Some("30"));
    assert!(refused.said.starts_with("too many requests from shop's app ("), "{}", refused.said);
    assert!(refused.said.contains("the API takes 2 a minute from each app's own key"), "{}", refused.said);
    let ada = member_of(&state, "team_default", "ada").await;
    assert_eq!(read(&app, &ada).await.status, StatusCode::OK, "the app's people are counted apart from it");
    assert_eq!(read(&app, &ada).await.status, StatusCode::TOO_MANY_REQUESTS, "by a person's limit");
}

#[tokio::test]
async fn a_servers_agent_is_held_by_its_servers_limit_and_another_server_and_the_operators_agent_are_not() {
    let limits = ApiLimits { caller: None, team: None, app: None, server: rate(2, 60) };
    let (app, state, _) = held_to(limits).await;
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let key = |server: &str| keys.issue(&TeamId::first(), &ServerId::parse(server).unwrap());
    let claim = |server: &str| json!({"server": server});
    let (one, two) = (key("srv_1"), key("srv_2"));
    for _ in 0..2 {
        let claimed = send(&app, Method::POST, "/v1/agent/claim", Some(claim("srv_1")), &one).await;
        assert!(claimed.status.is_success(), "{claimed:?}");
    }
    let refused = send(&app, Method::POST, "/v1/agent/claim", Some(claim("srv_1")), &one).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.retry_after.as_deref(), Some("30"));
    assert!(
        refused.said.starts_with("too many requests from srv_1's agent: the API takes 2 a minute"),
        "{refused:?}"
    );
    let other = send(&app, Method::POST, "/v1/agent/claim", Some(claim("srv_2")), &two).await;
    assert!(other.status.is_success(), "another server is counted apart: {other:?}");
    for _ in 0..10 {
        let operators = send(&app, Method::POST, "/v1/agent/claim", Some(claim("srv_1")), AGENT_TOKEN).await;
        assert!(operators.status.is_success(), "the operator's agent token is never counted: {operators:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_sent_at_once_past_a_callers_rate_let_exactly_its_burst_through() {
    let limits = ApiLimits { caller: rate(5, 60), team: None, app: None, server: None };
    let (app, state, _) = held_to(limits).await;
    let ada = member_of(&state, "team_default", "ada").await;
    let tasks: Vec<_> = (0..40)
        .map(|_| {
            let (app, ada) = (app.clone(), ada.clone());
            tokio::spawn(async move { read(&app, &ada).await.status })
        })
        .collect();
    let mut answered = 0;
    for task in tasks {
        if task.await.unwrap() == StatusCode::OK {
            answered += 1;
        }
    }
    assert_eq!(answered, 5);
}
