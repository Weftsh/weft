//! The audit trail's refusals and secret reads (decision 0190): a request refused is written down with why, once a
//! minute for each caller and operation; a read that hands out a secret is written down; no other read is.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{Method as Wire, OPERATIONS};
use weft_domain::{Activity, TeamId};
use weft_ports::ActivityStore;

use super::super::router;
use super::app_key_tests::{claimed_env_in, key_in};
use super::tests::{State, TOKEN, call, state};
use crate::audit::SECRET_READS;

const SET: &str = "/v1/projects/shop/env/API_KEY";

/// A control plane on a clock the test moves, with the project `shop`.
async fn with_shop() -> (axum::Router, State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    (app, state, clock)
}

async fn trail(state: &State, team: &str) -> Vec<Activity> {
    state.activity.recent(&TeamId::parse(team).unwrap(), 50).await.unwrap()
}

async fn agent_token(app: &axum::Router) -> String {
    let made = json!({"name": "claude", "project": "shop"});
    let (_, made) = call(app, Method::POST, "/v1/tokens", Some(made), Some(TOKEN)).await;
    made["token"].as_str().unwrap().to_owned()
}

/// The attack: an agent token sends what it may not, again and again, to push the team's changes out of sight.
#[tokio::test]
async fn writes_down_a_refusal_with_why_once_a_minute_however_often_it_is_sent() {
    let (app, state, clock) = with_shop().await;
    let claude = agent_token(&app).await;
    let secret = json!({"value": "s3cr3t-value"});
    let mut said = String::new();
    for _ in 0..20 {
        let (status, refused) = call(&app, Method::PUT, SET, Some(secret.clone()), Some(&claude)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        said = refused["message"].as_str().unwrap().to_owned();
    }
    let rollback =
        call(&app, Method::POST, "/v1/projects/shop/rollback", Some(json!({})), Some(&claude)).await;
    assert_eq!(rollback.0, StatusCode::FORBIDDEN, "{}", rollback.1);
    let entries = trail(&state, "team_default").await;
    let refused: Vec<&Activity> = entries.iter().filter(|e| e.what.ends_with("(refused)")).collect();
    let what: Vec<&str> = refused.iter().map(|e| e.what.as_str()).collect();
    assert_eq!(
        what,
        ["projects.rollback /v1/projects/shop/rollback (refused)", &format!("env.set {SET} (refused)")],
        "one a minute for each operation: {entries:?}"
    );
    let set = refused[1];
    assert!(set.by.starts_with("agent token claude ("), "{}", set.by);
    assert_eq!((set.why.as_str(), set.done), (said.as_str(), false), "why, as the caller was told");
    assert!(
        entries.iter().any(|e| e.what == "projects.create /v1/projects"),
        "the team's change is in sight"
    );
    assert!(entries.iter().all(|e| !e.what.contains("s3cr3t") && !e.why.contains("s3cr3t")));
    clock.advance(Duration::from_secs(59));
    call(&app, Method::PUT, SET, Some(secret.clone()), Some(&claude)).await;
    assert_eq!(trail(&state, "team_default").await.len(), entries.len(), "still within the minute");
    clock.advance(Duration::from_secs(1));
    call(&app, Method::PUT, SET, Some(secret), Some(&claude)).await;
    let again = trail(&state, "team_default").await;
    assert_eq!(again.len(), entries.len() + 1, "a minute on, it is written again: {again:?}");
}

#[tokio::test]
async fn writes_down_each_caller_refused_apart_and_a_refused_read_too() {
    let (app, state, _) = with_shop().await;
    let claude = agent_token(&app).await;
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let member = state.accounts().issue_token(&team, &login).await.unwrap().token;
    for token in [&member, &claude, &member] {
        assert_eq!(call(&app, Method::GET, "/v1/abuse", None, Some(token)).await.0, StatusCode::FORBIDDEN);
    }
    let entries = trail(&state, "team_default").await;
    let by: Vec<&str> =
        entries.iter().filter(|e| e.what == "abuse.list /v1/abuse (refused)").map(|e| &*e.by).collect();
    assert_eq!(by.len(), 2, "the member and the agent token, once each: {entries:?}");
    assert!(by.contains(&"octocat"), "{by:?}");
    assert!(entries.iter().all(|e| e.why.is_empty() || e.why.contains("operator")), "{entries:?}");
}

#[tokio::test]
async fn writes_down_an_apps_own_key_refused_though_not_what_it_may_do() {
    let state = state();
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let key = key_in(&env);
    let jobs = "/v1/projects/shop/jobs";
    assert_eq!(
        call(&app, Method::POST, jobs, Some(json!({"path": "/a"})), Some(&key)).await.0,
        StatusCode::OK
    );
    assert_eq!(call(&app, Method::GET, jobs, None, Some(&key)).await.0, StatusCode::FORBIDDEN);
    let entries = trail(&state, "team_default").await;
    let by_the_app: Vec<&str> =
        entries.iter().filter(|e| e.by.contains("'s app")).map(|e| &*e.what).collect();
    assert_eq!(
        by_the_app,
        ["jobs.list /v1/projects/shop/jobs (refused)"],
        "its own traffic is not: {entries:?}"
    );
}

#[tokio::test]
async fn writes_down_a_read_that_hands_out_a_secret_and_no_other_read() {
    let (app, state, _) = with_shop().await;
    call(&app, Method::PUT, SET, Some(json!({"value": "s3cr3t-value"})), Some(TOKEN)).await;
    let (status, pulled) =
        call(&app, Method::GET, "/v1/projects/shop/env/values/production", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{pulled}");
    call(&app, Method::GET, "/v1/projects/shop/env", None, Some(TOKEN)).await;
    call(&app, Method::GET, "/v1/projects/shop", None, Some(TOKEN)).await;
    let entries = trail(&state, "team_default").await;
    let what: Vec<&str> = entries.iter().map(|e| e.what.as_str()).collect();
    assert_eq!(
        what,
        [
            "env.pull /v1/projects/shop/env/values/production",
            &format!("env.set {SET}"),
            "projects.create /v1/projects"
        ]
    );
    assert!(
        entries[0].done && entries[0].by == "the operator's token" && !entries[0].what.contains("s3cr3t")
    );
}

#[test]
fn every_secret_read_is_in_the_contract() {
    for id in SECRET_READS {
        let found = OPERATIONS.iter().find(|op| op.id == *id);
        assert!(found.is_some(), "{id} is not in the contract");
        // `env.export` is POST: ciphertext by email, one-time key in the HTTP answer (decision 0200).
        if *id != "env.export" {
            assert!(found.is_some_and(|op| op.method == Wire::Get), "{id} is not a GET in the contract");
        }
    }
}
