//! Every call an agent makes for its server says the server is there, not only a claim for work: a server whose agent
//! is busy with a long build makes no claim until the build ends, and renews the build's lease meanwhile.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;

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
