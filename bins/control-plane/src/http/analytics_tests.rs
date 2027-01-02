//! Product analytics (decision 0028): every operation is an event by its contract id, and the funnel's steps.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_fakes::RecordingAnalytics;
use weft_contracts::{OPERATIONS, operation_at};
use weft_domain::Captured;

use super::super::router;
use super::tests::{TOKEN, agent, call, state};

/// What was captured once the spawned sends have run.
async fn captured(analytics: &RecordingAnalytics) -> Vec<Captured> {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    analytics.captured()
}

fn named<'a>(events: &'a [Captured], event: &str) -> Vec<&'a Captured> {
    events.iter().filter(|e| e.event == event).collect()
}

/// The gate (PRD: "PostHog event for every new user action"): an operation is its own event, so one added
/// to the contract is counted without anyone remembering to.
#[test]
fn names_every_operation_in_the_contract_by_one_event_of_its_own() {
    for op in OPERATIONS {
        assert_eq!(operation_at(op.method.as_str(), op.path).map(|o| o.id), Some(op.id), "{}", op.id);
    }
}

#[tokio::test]
async fn counts_an_operation_that_succeeds_for_the_team_and_one_that_fails_not_at_all() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    let team = state.analytics_id(&weft_domain::TeamId::first()).to_string();
    let app = router(state);
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop.clone()), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CONFLICT
    );
    call(&app, Method::GET, "/v1/projects/shop", None, Some(TOKEN)).await;
    let events = captured(&analytics).await;
    let created = named(&events, "projects.create");
    assert_eq!(created.len(), 1, "the refused create is not counted: {events:?}");
    assert_eq!(
        (created[0].distinct_id.as_str(), created[0].properties["by"].as_str()),
        (team.as_str(), "operator")
    );
    assert_eq!(named(&events, "projects.get").len(), 1);
}

/// Every event, the funnel's and the operations' alike, says which product and app sent it, in which
/// environment, under which release (issue 2573), as the frontends' events say of themselves.
#[tokio::test]
async fn tags_every_event_with_product_app_environment_and_release() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    let app = router(state);
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let events = captured(&analytics).await;
    assert!(!events.is_empty(), "an operation was counted");
    for event in &events {
        assert_eq!(event.properties["product"], "weft", "{}", event.event);
        assert_eq!(event.properties["app"], "weft", "{}", event.event);
        assert_eq!(event.properties["environment"], "production", "{}", event.event);
        assert_eq!(event.properties["release"], weft_contracts::release().as_str(), "{}", event.event);
    }
}

#[tokio::test]
async fn sends_the_funnel_steps_a_server_and_a_first_live_url_make() {
    let analytics = RecordingAnalytics::default();
    let app = router(state().with_analytics(analytics.clone()));
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    for _ in 0..2 {
        call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
        let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
        let id = claimed["job"]["id"].as_str().unwrap().to_owned();
        let report = json!({"server": "srv_1", "succeeded": true});
        agent(&app, &format!("/v1/agent/jobs/{id}/report"), report).await;
    }
    let events = captured(&analytics).await;
    let connected = named(&events, "server_connected");
    assert_eq!(connected.len(), 1, "its first call only");
    assert_eq!(connected[0].properties["server"], "srv_1");
    let live: Vec<&str> = named(&events, "live_url").iter().map(|e| e.properties["first"].as_str()).collect();
    assert_eq!(live, ["true", "false"]);
}

#[tokio::test]
async fn sends_nothing_anywhere_without_analytics_set_up() {
    let state = state();
    assert!(state.analytics.is_none(), "a self-hosted control plane sends nothing unless told where");
}

#[tokio::test]
async fn writes_down_every_change_by_whom_and_no_reading_and_no_value() {
    let state = state();
    let activity = std::sync::Arc::clone(&state.activity);
    let app = router(state);
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop.clone()), Some(TOKEN)).await;
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    call(&app, Method::GET, "/v1/projects", None, Some(TOKEN)).await;
    let secret = json!({"value": "s3cr3t-value"});
    call(&app, Method::PUT, "/v1/projects/shop/env/API_KEY", Some(secret), Some(TOKEN)).await;
    let trail =
        weft_ports::ActivityStore::recent(&*activity, &weft_domain::TeamId::first(), 10).await.unwrap();
    let what: Vec<&str> = trail.iter().map(|e| e.what.as_str()).collect();
    assert_eq!(
        what,
        ["env.set /v1/projects/shop/env/API_KEY", "projects.create /v1/projects"],
        "no refusals, no reads"
    );
    assert!(trail.iter().all(|e| e.by == "the operator's token" && e.done && !e.what.contains("s3cr3t")));
}
