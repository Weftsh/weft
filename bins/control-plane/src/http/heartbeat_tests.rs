//! Every call an agent makes for its server says the server is there, not only a claim for work: a server whose agent
//! is busy with a long build makes no claim until the build ends, and renews the build's lease meanwhile. One that waits
//! for its reports' turn at the database claims only after them (decision 1416).

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::{BuildPolicy, ServerKeys};
use weft_domain::{RAN_TOO_LONG, ServerId, TeamId};

use super::tests::{TOKEN, agent, call, state};

async fn status_of(app: &axum::Router, server: &str) -> Value {
    let (_, servers) = call(app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let listed = servers.as_array().cloned().unwrap_or_default();
    listed.into_iter().find(|s| s["id"] == server).map_or(Value::Null, |s| s["status"].clone())
}

#[tokio::test]
async fn a_server_whose_agent_renews_a_long_build_reads_online_throughout() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = super::router(state);
    call(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"})), Some(TOKEN))
        .await;
    call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let (status, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let id = claimed["job"]["id"].as_str().expect("srv_1 is given the build").to_owned();
    // Five minutes of building, the lease renewed every ten seconds, and no claim made meanwhile.
    for step in 1..=30 {
        clock.advance(Duration::from_secs(10));
        let (status, renewed) =
            agent(&app, &format!("/v1/agent/jobs/{id}/renew"), json!({"server": "srv_1"})).await;
        assert_eq!(status, StatusCode::OK, "{renewed}");
        assert_eq!(status_of(&app, "srv_1").await, "online", "{} s into the build", step * 10);
    }
}

#[tokio::test]
async fn a_renew_after_the_time_limit_still_heartbeats_and_fails_the_build_clearly() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    // Two renewals: enough to hit the limit quickly, and to keep calling after it.
    state.build_policy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 3, max_renewals: 2 };
    let app = super::router(state);
    call(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"})), Some(TOKEN))
        .await;
    call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let (status, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let id = claimed["job"]["id"].as_str().expect("job").to_owned();
    for _ in 0..2 {
        clock.advance(Duration::from_secs(10));
        let (status, _) =
            agent(&app, &format!("/v1/agent/jobs/{id}/renew"), json!({"server": "srv_1"})).await;
        assert_eq!(status, StatusCode::OK);
    }
    // A minute of quiet would mark the server offline; renewals after the limit still count as calls.
    for step in 1..=7 {
        clock.advance(Duration::from_secs(10));
        let (status, body) =
            agent(&app, &format!("/v1/agent/jobs/{id}/renew"), json!({"server": "srv_1"})).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(status_of(&app, "srv_1").await, "online", "{} s past the time limit", step * 10);
    }
    let (_, deployments) = call(&app, Method::GET, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let error = deployments.as_array().and_then(|all| all[0]["error"].as_str());
    assert_eq!(error, Some(RAN_TOO_LONG), "{deployments}");
}

/// What an agent sends once it has taken its routing table, and before it claims again.
const AFTER_ITS_TABLE: [(&str, &str); 3] =
    [("/v1/agent/metrics", "minutes"), ("/v1/agent/disk", "apps"), ("/v1/agent/apps", "apps")];

/// srv_1, which claimed just now, and its own key.
async fn claimed_once(clock: &Arc<ManualClock>) -> (axum::Router, String) {
    let mut state = state();
    state.clock = clock.clone();
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let key = keys.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let app = super::router(state);
    let hello = json!({"server": "srv_1"});
    let (status, claimed) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&key)).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    (app, key)
}

#[tokio::test]
async fn a_server_whose_reports_wait_their_turn_reads_online_throughout() {
    for (path, list) in AFTER_ITS_TABLE {
        let clock = Arc::new(ManualClock::at(1_000_000));
        let (app, key) = claimed_once(&clock).await;
        // Two minutes without a claim, as a server's reports are answered half a minute late each.
        for step in 1..=4 {
            clock.advance(Duration::from_secs(30));
            let report = json!({"server": "srv_1", list: []});
            let (status, answer) = call(&app, Method::POST, path, Some(report), Some(&key)).await;
            assert!(status.is_success(), "{path}: {status} {answer}");
            assert_eq!(status_of(&app, "srv_1").await, "online", "{path}, {} s after its claim", step * 30);
        }
    }
}

/// An agent that cannot take its routing table still sends its log lines, its hygiene and what it asks beside its
/// claims: none of them says that the server can be given work, and it goes on reading offline.
#[tokio::test]
async fn what_an_agent_sends_without_a_routing_table_leaves_its_server_offline() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, key) = claimed_once(&clock).await;
    clock.advance(Duration::from_secs(61));
    for (method, path, body) in [
        (Method::POST, "/v1/agent/logs", Some(json!({"server": "srv_1", "lines": []}))),
        (Method::GET, "/v1/agent/routes?server=srv_1", None),
        (Method::POST, "/v1/agent/deliveries/claim", Some(json!({"server": "srv_1", "most": 1}))),
    ] {
        let (status, answer) = call(&app, method, path, body, Some(&key)).await;
        assert!(status.is_success(), "{path}: {status} {answer}");
        assert_eq!(status_of(&app, "srv_1").await, "offline", "{path}");
    }
}
