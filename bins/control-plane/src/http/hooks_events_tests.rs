//! What a team's webhooks are told of its deploys, through the agents' own calls (decisions 0209 and 0236): each end of
//! a deploy once, whichever way it ended and however often it is said, and all that is due in one look.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{CannedProbe, ManualClock, MemoryWebhookPoster, RecordingControlPlaneLog};
use weft_application::BuildPolicy;
use weft_domain::{
    AgentReport, ServerHygiene, ServerId, ServerLabel, TeamId, Timestamp, UnattendedStanding,
    WebhookEventType,
};
use weft_ports::{Clock, DeploymentStore, HygieneStore, ServerStore};

use super::tests::{State, agent, authed, state};
use crate::posthog_logs::send_on;
use crate::telemetry::subscriber;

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

/// `server` says how many security updates wait for it, or that it could not tell, with every other check well.
async fn hygiene(app: &Router, server: &str, security_updates: Option<u32>) {
    let said = json!({"security_updates_pending": security_updates, "reboot_required": false,
                      "unattended_upgrades": "active", "ssh_password_auth": false, "firewall_active": true});
    let (status, body) = agent(app, "/v1/agent/hygiene", json!({"server": server, "hygiene": said})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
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

/// The store failed as the event was queued, and the queue was told all the same: nobody ever heard of the deploy's end.
#[tokio::test]
async fn a_deploy_whose_end_could_not_be_queued_is_told_failed_by_a_later_look() {
    let (app, state, clock) = shop().await;
    for _ in 0..POLICY.max_attempts {
        claimed(&app, "srv_1").await.unwrap();
        clock.advance(Duration::from_secs(31));
    }
    state.webhooks.refuse_messages(true);
    crate::hooks::fail_quiet_deploys(&state).await;
    state.webhooks.refuse_messages(false);
    assert_eq!(told(&app).await, ["deploy.started"]);
    for _ in 0..2 {
        clock.advance(weft_ports::UNTOLD_AFTER);
        crate::hooks::fail_quiet_deploys(&state).await;
        assert_eq!(told(&app).await, ["deploy.started", "deploy.failed"]);
    }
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

/// The control plane stopped once the deploy was kept ready, and its server is gone with what it had to say.
#[tokio::test]
async fn a_deploy_left_ready_as_the_control_plane_stopped_is_told_succeeded_once() {
    let (app, state, clock) = shop().await;
    let job = claimed(&app, "srv_1").await.unwrap();
    state.deployments.lose_write(2);
    assert_eq!(report(&app, &job, "srv_1", true).await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(told(&app).await, ["deploy.started"]);
    for _ in 0..2 {
        clock.advance(Duration::from_secs(60));
        crate::hooks::fail_quiet_deploys(&state).await;
        assert_eq!(told(&app).await, ["deploy.started", "deploy.succeeded"]);
    }
    assert_eq!(report(&app, &job, "srv_1", true).await, StatusCode::OK, "its server was there after all");
    assert_eq!(told(&app).await, ["deploy.started", "deploy.succeeded"]);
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
    let projects = state.projects().list(&team).await.unwrap();
    let asks = |id: &str| {
        let (state, team, server) = (state.clone(), team.clone(), ServerId::parse(id).unwrap());
        let projects = projects.clone();
        async move { state.builds().claim_for(&server, &team, true, &projects, true).await.unwrap().job }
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
    assert_eq!(
        state.offline(&probe).look(|told| async { told }).await.unwrap().told.len(),
        1,
        "told, and nothing more"
    );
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

/// The read of who misses the event failed: that look queues nothing and says so, and the next one queues it.
#[tokio::test]
async fn an_outage_whose_webhooks_could_not_be_read_is_logged_and_queued_by_the_next_look() {
    let (app, state, clock) = shop_told_of(&["server.offline"]).await;
    claimed(&app, "srv_1").await;
    clock.advance(Duration::from_secs(61));
    let look = async || {
        let (subscriber, _events, switch) = subscriber();
        let kept = switch.on(tracing::Level::WARN).unwrap();
        let here = tracing::subscriber::set_default(subscriber);
        crate::offline::look_at_every_server(&state, &CannedProbe::default()).await.unwrap();
        // The last holds on the lines: `send_on` ends once they are sent.
        drop((here, switch));
        let log = RecordingControlPlaneLog::default();
        send_on(kept, log.clone()).await;
        log.sent().iter().map(|line| format!("{} {:?}", line.message(), line.fields())).collect::<Vec<_>>()
    };
    state.webhooks.refuse_messages(true);
    let said = look().await;
    assert!(said.len() == 1 && said[0].starts_with("a webhook's event was not queued"), "{said:?}");
    assert!(said[0].contains("connection reset"), "{said:?}");
    assert_eq!(told(&app).await, [""; 0]);
    state.webhooks.refuse_messages(false);
    assert_eq!(look().await, [""; 0]);
    assert_eq!(told(&app).await, ["server.offline"]);
}

/// The event could be asked for, and nothing raised it: a server needed attention and nobody was told.
#[tokio::test]
async fn a_server_that_comes_to_need_attention_is_told_to_its_own_team_once_a_turn() {
    let (app, state, clock) = shop_told_of(&["server.hygiene_alert"]).await;
    let other = TeamId::parse("team_other").unwrap();
    let asked = [WebhookEventType::ServerHygieneAlert];
    let theirs = state.hooks().create(&other, "https://hooks.example.com/b", &asked, true).await.unwrap();
    hygiene(&app, "srv_1", Some(0)).await;
    assert_eq!(told(&app).await, [""; 0], "all is well");
    for found in [Some(2), Some(2), Some(5), None, Some(1)] {
        clock.advance(Duration::from_secs(1_800));
        hygiene(&app, "srv_1", found).await;
        assert_eq!(told(&app).await, ["server.hygiene_alert"], "{found:?}: the same turn");
    }
    hygiene(&app, "srv_1", Some(0)).await;
    clock.advance(Duration::from_secs(1_800));
    hygiene(&app, "srv_1", Some(1)).await;
    assert_eq!(told(&app).await, ["server.hygiene_alert"; 2], "well between them, so another turn");
    let to_them = state.hooks().deliveries(&other, &theirs.endpoint.id).await.unwrap();
    assert!(to_them.is_empty(), "{to_them:?}");
}

/// A control plane that stopped between keeping a report and queueing its event: the next report finds the turn begun.
#[tokio::test]
async fn an_alert_lost_on_the_way_is_made_up_for_by_the_next_report() {
    let (app, state, clock) = shop_told_of(&["server.hygiene_alert"]).await;
    let said = ServerHygiene {
        server: ServerId::parse("srv_1").unwrap(),
        at: clock.now(),
        security_updates_pending: Some(2),
        updates_pending: None,
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Active,
        ssh_password_auth: Some(false),
        firewall_active: Some(true),
        tls_cert_expires_in_days: None,
        agent_version: None,
        runtime_version: None,
        target_version: None,
        version_drift: false,
        cve_summary: None,
    };
    assert!(state.hygiene.record(&TeamId::first(), said).await.unwrap().is_some());
    assert_eq!(told(&app).await, [""; 0], "kept, and nothing more");
    clock.advance(Duration::from_secs(1_800));
    hygiene(&app, "srv_1", Some(2)).await;
    assert_eq!(told(&app).await, ["server.hygiene_alert"]);
}

/// Where each event a webhook may ask for is raised: the file, and the call in it.
const RAISED: [(WebhookEventType, &str, &str); 5] = [
    (WebhookEventType::DeployStarted, include_str!("agent.rs"), "hooks::deploy_started("),
    (WebhookEventType::DeploySucceeded, include_str!("agent_report.rs"), "hooks::deploy_reported("),
    (WebhookEventType::DeployFailed, include_str!("agent_report.rs"), "hooks::deploy_reported("),
    (WebhookEventType::ServerOffline, include_str!("../offline.rs"), "hooks::servers_offline("),
    (WebhookEventType::ServerHygieneAlert, include_str!("hygiene.rs"), "hooks::server_needs_attention("),
];

/// Two events were offered that nothing raised: whoever asked for them alone heard nothing, and was not told so.
#[test]
fn every_event_a_webhook_may_ask_for_is_raised_somewhere_and_no_other_is() {
    let hooks = include_str!("../hooks.rs");
    for event in WebhookEventType::ALL {
        let offered = WebhookEventType::OFFERED.contains(&event);
        let place = RAISED.iter().find(|(raised, ..)| *raised == event);
        assert_eq!(
            place.is_some(),
            offered,
            "{event}: offer it where something raises it, and name that here"
        );
        assert_eq!(hooks.contains(&format!("WebhookEventType::{event:?}")), offered, "{event}: in hooks.rs");
        let calls = place.is_none_or(|(_, source, call)| source.contains(call));
        assert!(calls, "{event}: nothing calls what raises it");
    }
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

/// Its team removed the preview: nothing went wrong that they need to hear of (decision 0258).
#[tokio::test]
async fn a_deploy_whose_preview_is_removed_before_it_is_built_is_told_nothing() {
    let (app, state, _) = shop().await;
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let removed = weft_domain::Removed { at: Timestamp::from_millis(1_000_000), by: "ada".to_owned() };
    state.deployments.remove_branch(&project, "main", None, removed).await.unwrap();
    assert_eq!(claimed(&app, "srv_1").await, None);
    assert_eq!(told(&app).await, Vec::<String>::new());
    let (_, listed) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert!(listed.to_string().contains("its preview was removed before it was built"), "{listed}");
}
