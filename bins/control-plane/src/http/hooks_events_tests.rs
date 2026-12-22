//! What a team's webhooks are told of its deploys, through the agents' own calls (decisions 0209 and 0236): each end of
//! a deploy once, whichever way it ended and however often it is said, and all that is due in one look.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{CannedProbe, ManualClock, MemoryWebhookPoster};
use weft_application::BuildPolicy;
use weft_domain::{AgentReport, ServerId, ServerLabel, TeamId, Timestamp};
use weft_ports::{Clock, ServerStore};

use super::tests::{State, agent, authed, state};

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 2 };

/// A project called shop with a deploy waiting, and a webhook told of everything deploys do.
async fn shop() -> (Router, State, Arc<ManualClock>) {
    shop_told_of(&["deploy.started", "deploy.succeeded", "deploy.failed"]).await
}

async fn shop_told_of(events: &[&str]) -> (Router, State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    (state.clock, state.build_policy) = (clock.clone(), POLICY);
    let app = super::router(state.clone());
    let hook = json!({"url": "https://hooks.example.com/weft", "events": events});
    let (status, _) = authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    assert_eq!(status, StatusCode::CREATED);
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    (app, state, clock)
}

/// The job `server` is handed, by its id.
async fn claimed(app: &Router, server: &str) -> Option<String> {
    let (status, claimed) = agent(app, "/v1/agent/claim", json!({"server": server})).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    claimed["job"]["id"].as_str().map(str::to_owned)
}

async fn report(app: &Router, job: &str, server: &str, succeeded: bool) -> StatusCode {
    let body = json!({"server": server, "succeeded": succeeded});
    agent(app, &format!("/v1/agent/jobs/{job}/report"), body).await.0
}

/// The events the webhook was queued, oldest first.
async fn told(app: &Router) -> Vec<String> {
    let (_, hooks) = authed(app, Method::GET, "/v1/hooks", None).await;
    let path = format!("/v1/hooks/{}/deliveries", hooks[0]["id"].as_str().unwrap());
    let (_, rows) = authed(app, Method::GET, &path, None).await;
    let event = |row: &Value| row["event"].as_str().unwrap().to_owned();
    rows.as_array().unwrap().iter().rev().map(event).collect()
}

/// An agent whose report was taken and its answer lost sends it again: that was a second event, under a second id.
#[tokio::test]
async fn a_deploy_is_told_started_and_ended_once_though_its_report_comes_twice() {
    let (app, _, _) = shop().await;
    let job = claimed(&app, "srv_1").await.unwrap();
    for _ in 0..2 {
        assert_eq!(report(&app, &job, "srv_1", true).await, StatusCode::OK);
    }
    assert_eq!(told(&app).await, ["deploy.started", "deploy.succeeded"]);
}

/// Nobody was told of a deploy that failed with its server gone, the one a team most needs to hear of.
#[tokio::test]
async fn a_deploy_whose_server_goes_quiet_is_told_failed_with_no_server_left_to_ask() {
    let (app, state, clock) = shop().await;
    for _ in 0..POLICY.max_attempts {
        claimed(&app, "srv_1").await.unwrap();
        clock.advance(Duration::from_secs(31));
    }
    crate::hooks::fail_quiet_deploys(&state).await;
    assert_eq!(told(&app).await, ["deploy.started", "deploy.failed"], "started once, tried twice");
}

#[tokio::test]
async fn a_deploy_whose_server_goes_quiet_is_told_failed_as_another_server_asks_for_work() {
    let (app, _, clock) = shop().await;
    for _ in 0..POLICY.max_attempts {
        claimed(&app, "srv_1").await.unwrap();
        clock.advance(Duration::from_secs(31));
    }
    assert_eq!(claimed(&app, "srv_2").await, None);
    assert_eq!(told(&app).await, ["deploy.started", "deploy.failed"]);
}

#[tokio::test]
async fn a_build_past_its_time_limit_is_told_failed() {
    let (app, _, clock) = shop().await;
    let job = claimed(&app, "srv_1").await.unwrap();
    for _ in 0..=POLICY.max_renewals {
        clock.advance(Duration::from_secs(10));
        agent(&app, &format!("/v1/agent/jobs/{job}/renew"), json!({"server": "srv_1"})).await;
    }
    assert_eq!(told(&app).await, ["deploy.started", "deploy.failed"]);
}

/// A deploy built ahead ends with its prebuild when that fails, and its own job is never handed out (decision 0094).
#[tokio::test]
async fn a_deploy_whose_prebuild_fails_is_told_failed() {
    let (app, state, _) = shop().await;
    let team = TeamId::first();
    for (id, labels, builds_ahead) in [("srv_app", "prod,preview", false), ("srv_build", "build", true)] {
        let report = AgentReport { builds_ahead, ..AgentReport::new("0.1.0", Some(4096)) };
        let server = ServerId::parse(id).unwrap();
        state.servers.seen(&server, &team, &report, state.clock.now()).await.unwrap();
        state.servers.label(&team, &server, ServerLabel::parse_set(labels).unwrap()).await.unwrap();
    }
    let asks = |id: &str| {
        let (state, team, server) = (state.clone(), team.clone(), ServerId::parse(id).unwrap());
        async move { state.builds().claim_for(&server, &team, true, |_| true).await.unwrap().job }
    };
    assert_eq!(asks("srv_app").await, None, "its job waits for the prebuild");
    let ahead = asks("srv_build").await.unwrap();
    assert!(ahead.kind.is_ahead());
    assert_eq!(report(&app, ahead.id.as_str(), "srv_build", false).await, StatusCode::OK);
    assert_eq!(told(&app).await, ["deploy.failed"]);
}

/// A failover tells the team first, half a minute before any look does, and its telling queued nothing: a team whose
/// apps were started on another server was never sent `server.offline`.
#[tokio::test]
async fn a_server_whose_apps_were_started_elsewhere_is_told_offline_once() {
    let (app, state, clock) = shop_told_of(&["server.offline"]).await;
    let job = claimed(&app, "srv_1").await.unwrap();
    assert_eq!(report(&app, &job, "srv_1", true).await, StatusCode::OK);
    clock.advance(Duration::from_secs(31));
    claimed(&app, "srv_2").await;
    let probe = CannedProbe::default();
    let started = Timestamp::from_millis(0);
    let passed = crate::failover::fail_over_every_failed_server(&state, &probe, started).await.unwrap();
    assert!(passed.iter().any(|failed| failed.told.is_some()), "{passed:?}");
    assert_eq!(told(&app).await, ["server.offline"]);
    clock.advance(Duration::from_secs(30));
    crate::offline::look_at_every_server(&state, &probe).await.unwrap();
    assert_eq!(told(&app).await, ["server.offline"], "the look after has nothing to add");
}

/// The control plane that marked the outage told stopped before it queued the event, and every later look found it told.
#[tokio::test]
async fn an_outage_marked_told_with_its_event_not_queued_is_queued_by_the_next_look() {
    let (app, state, clock) = shop_told_of(&["server.offline"]).await;
    claimed(&app, "srv_1").await;
    clock.advance(Duration::from_secs(61));
    let probe = CannedProbe::default();
    assert_eq!(state.offline(&probe).look().await.unwrap().len(), 1, "told, and nothing more");
    assert_eq!(told(&app).await, [""; 0]);
    for _ in 0..2 {
        crate::offline::look_at_every_server(&state, &probe).await.unwrap();
        assert_eq!(told(&app).await, ["server.offline"]);
        clock.advance(Duration::from_secs(30));
    }
    claimed(&app, "srv_1").await;
    crate::offline::look_at_every_server(&state, &probe).await.unwrap();
    clock.advance(Duration::from_secs(61));
    crate::offline::look_at_every_server(&state, &probe).await.unwrap();
    assert_eq!(told(&app).await, ["server.offline"; 2], "another outage is another event");
}

/// A look sent twenty deliveries and no more, however many were due: the rest waited half a minute for each twenty.
#[tokio::test]
async fn one_look_sends_all_that_is_due() {
    let (app, mut state, _) = shop().await;
    let poster = Arc::new(MemoryWebhookPoster::succeeding());
    state.webhook_sending.poster = poster.clone();
    for _ in 0..45 {
        let (status, _) = authed(&app, Method::POST, "/v1/hooks/whook_1/test", Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(crate::hooks::send(&state).await.unwrap().sent, 45);
    assert_eq!(poster.posts().len(), 45);
}
