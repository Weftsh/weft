//! What the answer to a claim says of Weft's own lines (decision 0262): from which level a server that is switched on
//! sends them, in every kind of answer, and nothing to any other. What the switch costs, and a claim whose switch cannot
//! be read, are beside the database's trips (`database_trips_claims_tests.rs`).

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tracing::Level;
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_domain::{ServerId, Standing, TeamId};
use weft_ports::ServerStore as _;

use super::held_claim_tests::moment_of;
use super::router;
use super::session_tests::send;
use super::tests::{AGENT_TOKEN, State, TOKEN, call, state};
use crate::changes::HeldFor;
use crate::server_lines::ServerLines;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// A control plane that names release 1.4.0 and sends its own lines from `level`.
fn sending_from(level: Level) -> State {
    let mut state = state().with_server_lines(ServerLines::taken_from(level).0);
    state.release_version = "1.4.0".to_owned();
    state
}

async fn claim_with(app: &Router, key: &str, hello: Value) -> Value {
    let (status, answer) = call(app, Method::POST, "/v1/agent/claim", Some(hello), Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer
}

async fn claim(app: &Router, hello: Value) -> Value {
    claim_with(app, AGENT_TOKEN, hello).await
}

/// Switches `id`, which has called in, on or off.
async fn switch(state: &State, id: &str, on: bool) {
    assert!(state.servers.send_lines(&TeamId::first(), &server(id), on).await.unwrap());
}

/// srv_1, called in and switched on.
async fn switched_on(state: &State) -> Router {
    let app = router(state.clone());
    assert_eq!(claim(&app, json!({"server": "srv_1"})).await, json!({}), "every server is off to begin with");
    switch(state, "srv_1", true).await;
    app
}

async fn deploy_shop(app: &Router) {
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let (status, started) = call(app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
}

#[tokio::test]
async fn every_kind_of_answer_names_the_level_to_a_server_that_is_on() {
    let state = sending_from(Level::WARN);
    let app = switched_on(&state).await;
    let hello = json!({"server": "srv_1"});
    assert_eq!(claim(&app, hello.clone()).await, json!({"lines_from": "warn"}), "nothing to do");

    let moved = json!({"server": "srv_1", "wait_seconds": 20, "routes": "\"an older table\""});
    assert_eq!(claim(&app, moved).await, json!({"changed": true, "lines_from": "warn"}));

    let mut release = json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true});
    let told = claim(&app, release.clone()).await;
    assert_eq!((&told["update"]["action"], &told["lines_from"]), (&json!("take"), &json!("warn")), "{told}");
    release["routes_unread"] = json!("cannot read its routing table");
    let told = claim(&app, release).await;
    assert_eq!((&told["update"]["action"], &told["lines_from"]), (&json!("take"), &json!("warn")), "{told}");
    let unread = json!({"server": "srv_1", "routes_unread": "cannot read its routing table"});
    assert_eq!(claim(&app, unread).await, json!({"lines_from": "warn"}), "no release for it either");

    deploy_shop(&app).await;
    let given = claim(&app, hello).await;
    assert_eq!((given["job"].is_object(), &given["lines_from"]), (true, &json!("warn")), "{given}");
}

#[tokio::test]
async fn the_level_is_the_one_the_control_plane_sends_its_own_lines_from() {
    for (level, word) in [(Level::ERROR, "error"), (Level::WARN, "warn"), (Level::INFO, "info")] {
        let app = switched_on(&sending_from(level)).await;
        assert_eq!(claim(&app, json!({"server": "srv_1"})).await, json!({"lines_from": word}));
    }
}

#[tokio::test]
async fn a_control_plane_that_does_not_send_its_own_lines_asks_a_server_that_is_on_for_none() {
    let app = switched_on(&state()).await;
    assert_eq!(claim(&app, json!({"server": "srv_1"})).await, json!({}));
}

/// srv_1's claim, held once it has looked and found nothing to do.
async fn held(state: &State, app: &Router) -> JoinHandle<Value> {
    let bearer = format!("Bearer {AGENT_TOKEN}");
    let headers = [(header::AUTHORIZATION, bearer.as_str())];
    let table = send(app, Method::GET, "/v1/agent/routes?server=srv_1", &headers, None).await;
    let etag = table.headers[header::ETAG].to_str().unwrap();
    let hello = json!({"server": "srv_1", "wait_seconds": 20, "routes": etag});
    let app = app.clone();
    let held = tokio::spawn(async move { claim(&app, hello).await });
    while state.changes.held(&TeamId::first()) == 0 {
        tokio::task::yield_now().await;
    }
    held
}

/// Time stands still but for what waits, so a hold that ends early is seen to.
#[tokio::test(start_paused = true)]
async fn a_held_claim_says_how_the_switch_stands_as_it_is_answered_and_no_switch_ends_it() {
    for (on, answer) in [(true, json!({"lines_from": "info"})), (false, json!({}))] {
        let mut state = sending_from(Level::INFO);
        // At the server's own moment, so that nothing but a switch would end its hold before 20 seconds.
        let moment = moment_of("srv_1", HeldFor::Work, state.clock.now());
        state.clock = Arc::new(ManualClock::at(moment.as_millis()));
        let app = switched_on(&state).await;
        switch(&state, "srv_1", !on).await;
        let started = tokio::time::Instant::now();
        let held = held(&state, &app).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        switch(&state, "srv_1", on).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!held.is_finished(), "switching a server ends no hold");
        assert_eq!(held.await.unwrap(), answer);
        assert!(started.elapsed() >= Duration::from_secs(20), "{:?}", started.elapsed());
    }
}

/// srv_1 is on throughout, and so is the other team's srv_9.
#[tokio::test]
async fn a_server_that_is_off_removed_or_another_teams_is_told_nothing() {
    let state = sending_from(Level::WARN);
    let app = switched_on(&state).await;
    let unread = |id: &str| json!({"server": id, "routes_unread": "cannot read its routing table"});
    assert_eq!(claim(&app, json!({"server": "srv_2"})).await, json!({}), "off, beside one that is on");
    assert_eq!(claim(&app, unread("srv_2")).await, json!({}));

    let (other, srv_9) = (TeamId::parse("team_other").unwrap(), server("srv_9"));
    let theirs = ServerKeys { auth: state.server_keys.as_ref() }.issue(&other, &srv_9);
    claim_with(&app, &theirs, json!({"server": "srv_9"})).await;
    assert!(state.servers.send_lines(&other, &srv_9, true).await.unwrap());
    let own = claim_with(&app, &theirs, json!({"server": "srv_9"})).await;
    assert_eq!(own, json!({"lines_from": "warn"}), "its own agent is told");
    assert_eq!(claim(&app, unread("srv_9")).await, json!({}), "the operator's token is the first team's");
    let named = json!({"server": "srv_9"});
    let (status, refused) = call(&app, Method::POST, "/v1/agent/claim", Some(named), Some(AGENT_TOKEN)).await;
    assert_eq!((status, refused.get("lines_from")), (StatusCode::FORBIDDEN, None), "{refused}");

    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(state.servers.stand(&server("srv_1"), active, draining, false).await.unwrap());
    assert!(state.servers.retire(&server("srv_1")).await.unwrap());
    for hello in [json!({"server": "srv_1"}), unread("srv_1")] {
        assert_eq!(claim(&app, hello).await.get("lines_from"), None, "it was removed");
    }
}
