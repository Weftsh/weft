//! Held claims (decision 0043, `specs/tla/HeldClaim.tla`): a claim with nothing to do waits for a change of its
//! team, answers as soon as one gives it work or moves its routing table, and keeps waiting through changes
//! that do neither.

use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_testkit::time_that_ran::Limit;

use super::router;
use super::tests::{TOKEN, call, state};
use crate::changes::{HeldFor, held_for};
use crate::state::{AppState, InMemory};

type State = AppState<InMemory>;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn key_for(state: &State, team_id: &str) -> String {
    key_of(state, team_id, "srv_1")
}

fn key_of(state: &State, team_id: &str, server: &str) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue(&team(team_id), &ServerId::parse(server).unwrap())
}

/// The first moment from `from` on at which a claim of `server`'s is held for all of the 20 seconds.
pub(super) fn moment_of(server: &str, held: HeldFor, from: Timestamp) -> Timestamp {
    let (server, whole) = (ServerId::parse(server).unwrap(), Duration::from_secs(20));
    let mut turn = (0..20_000).map(|ms| from.plus(Duration::from_millis(ms)));
    turn.find(|at| held_for(&server, held, 20, *at) == whole).unwrap()
}

/// The `ETag` and body of the routing table srv_1 is sent.
async fn routes(app: &axum::Router, key: &str) -> (String, Value) {
    routes_of(app, key, "srv_1").await
}

async fn routes_of(app: &axum::Router, key: &str, server: &str) -> (String, Value) {
    let request = Request::builder()
        .uri(format!("/v1/agent/routes?server={server}"))
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let etag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (etag, serde_json::from_slice(&body).unwrap())
}

/// A claim that is out: its answer, how long it took, and the limit it began with, for one that is not to wait for its
/// hold to run out.
type Held = tokio::task::JoinHandle<(Value, Duration, Limit)>;

/// A claim from srv_1 that may be held for `seconds`, with the routing table `etag` names.
fn claim(app: &axum::Router, key: &str, seconds: u64, etag: &str) -> Held {
    claim_as(app, key, json!({"server": "srv_1", "wait_seconds": seconds, "routes": etag}))
}

fn claim_as(app: &axum::Router, key: &str, hello: Value) -> Held {
    let (app, key) = (app.clone(), key.to_owned());
    tokio::spawn(async move {
        let (started, limit) = (Instant::now(), Limit::of(Duration::from_secs(5)));
        let (status, answer) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&key)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        (answer, started.elapsed(), limit)
    })
}

/// Until the claim has subscribed to its team's changes.
async fn subscribed(state: &State, team_id: &str) {
    while state.changes.held(&team(team_id)) == 0 {
        tokio::task::yield_now().await;
    }
}

/// `shop`, with a build of main live in production.
async fn live_shop(app: &axum::Router, key: &str) {
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    call(app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let hello = json!({"server": "srv_1"});
    let (_, claimed) = call(app, Method::POST, "/v1/agent/claim", Some(hello), Some(key)).await;
    let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    let done = json!({"server": "srv_1", "succeeded": true});
    assert_eq!(call(app, Method::POST, &report, Some(done), Some(key)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_held_claim_gets_the_build_a_deploy_queues_while_it_waits() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let (etag, _) = routes(&app, &key).await;
    let held = claim(&app, &key, 20, &etag);
    subscribed(&state, "team_default").await;
    call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let (answer, _, limit) = held.await.unwrap();
    assert!(answer["job"]["id"].is_string(), "{answer}");
    assert!(!limit.is_over(), "answered by the deploy, not the hold running out: {:?}", limit.ran());
}

#[tokio::test]
async fn a_held_claim_says_its_routing_table_moved_when_a_domain_is_added() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    live_shop(&app, &key).await;
    let (etag, _) = routes(&app, &key).await;
    let held = claim(&app, &key, 20, &etag);
    subscribed(&state, "team_default").await;
    let domain = json!({"domain": "www.shop.example"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects/shop/domains", Some(domain), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let (answer, _, limit) = held.await.unwrap();
    assert_eq!(answer, json!({"changed": true}));
    assert!(!limit.is_over(), "{:?}", limit.ran());
    let (moved, table) = routes(&app, &key).await;
    assert_ne!(moved, etag);
    assert!(table.to_string().contains("www.shop.example"), "{table}");
}

#[tokio::test]
async fn a_claim_whose_routing_table_has_moved_is_answered_at_once() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    let (answer, _, limit) = claim(&app, &key, 20, "\"an older table\"").await.unwrap();
    assert_eq!(answer, json!({"changed": true}));
    assert!(!limit.is_over(), "{:?}", limit.ran());
}

#[tokio::test]
async fn a_held_claim_runs_out_when_nothing_changes() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    let (etag, _) = routes(&app, &key).await;
    let (answer, took, _) = claim(&app, &key, 1, &etag).await.unwrap();
    assert_eq!(answer, json!({}));
    assert!(took >= Duration::from_secs(1), "{took:?}");
}

/// An agent whose hold ran out claims again with the table it has, unread (`HeldClaim.tla`, `ClaimAgain`): what changed
/// while it held no claim was announced to nobody, and the next claim's first look finds it.
#[tokio::test]
async fn a_member_removed_between_two_claims_is_found_by_the_next_ones_first_look() {
    let state = state().with_github(weft_adapter_fakes::FakeGitHub::default());
    state.accounts().add_member(&team("team_default"), "octocat").await.unwrap();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    live_shop(&app, &key).await;
    let (etag, table) = routes(&app, &key).await;
    assert!(table["sign_in"]["members"].to_string().contains("octocat"), "{table}");
    assert_eq!(claim(&app, &key, 1, &etag).await.unwrap().0, json!({}), "its hold ran out");
    let (status, answer) = call(&app, Method::DELETE, "/v1/members/octocat", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (answer, _, limit) = claim(&app, &key, 20, &etag).await.unwrap();
    assert_eq!(answer, json!({"changed": true}));
    assert!(!limit.is_over(), "{:?}", limit.ran());
    let (_, table) = routes(&app, &key).await;
    assert!(!table["sign_in"]["members"].to_string().contains("octocat"), "{table}");
}

#[tokio::test]
async fn keeps_waiting_through_changes_that_give_it_no_work_and_leave_its_table_alone() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    live_shop(&app, &key).await;
    let (etag, _) = routes(&app, &key).await;
    let held = claim(&app, &key, 1, &etag);
    subscribed(&state, "team_default").await;
    // A variable is for the next build: the table is as it was, and there is nothing to build.
    let variable = json!({"value": "hello"});
    call(&app, Method::PUT, "/v1/projects/shop/env/GREETING", Some(variable), Some(TOKEN)).await;
    // Another team's change is not this claim's to hear.
    let theirs = {
        let (login, _) = state.accounts().add_member(&team("team_other"), "octocat").await.unwrap();
        state
            .accounts()
            .issue_token(&team("team_other"), &weft_testkit::github_account(&login))
            .await
            .unwrap()
            .token
    };
    let blog = json!({"name": "blog", "repo": "other/blog"});
    call(&app, Method::POST, "/v1/projects", Some(blog), Some(&theirs)).await;
    call(&app, Method::POST, "/v1/projects/blog/deployments", None, Some(&theirs)).await;
    let (answer, took, _) = held.await.unwrap();
    assert_eq!(answer, json!({}));
    assert!(took >= Duration::from_secs(1), "{took:?}");
}

/// srv_big, with the most free memory, and srv_2, held, both idle; and two new apps, `blog` and `shop`, whose deploys
/// were queued before srv_2 asked.
async fn two_new_apps_and_srv_2_held(state: &State, seconds: u64) -> (axum::Router, Held) {
    let app = router(state.clone());
    let hello = json!({"server": "srv_big", "memory_mb": 8192});
    let big = key_of(state, "team_default", "srv_big");
    call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&big)).await;
    for name in ["blog", "shop"] {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
        call(&app, Method::POST, &format!("/v1/projects/{name}/deployments"), None, Some(TOKEN)).await;
    }
    let key = key_of(state, "team_default", "srv_2");
    let (etag, _) = routes_of(&app, &key, "srv_2").await;
    let hello = json!({"server": "srv_2", "memory_mb": 1024, "wait_seconds": seconds, "routes": etag});
    let held = claim_as(&app, &key, hello);
    subscribed(state, "team_default").await;
    (app, held)
}

/// Decision 0247: srv_2 leaves both apps to srv_big, which takes one. The other is srv_2's from then on, and it hears so.
#[tokio::test]
async fn an_idle_server_is_given_a_new_app_as_soon_as_a_bigger_one_goes_to_work() {
    let state = state();
    let (app, held) = two_new_apps_and_srv_2_held(&state, 20).await;
    // srv_2 has looked once and waits: it has called in, and its hold is all that is left of its claim.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!held.is_finished(), "both apps are srv_big's to take");
    let big = key_of(&state, "team_default", "srv_big");
    let hello = json!({"server": "srv_big", "memory_mb": 8192});
    let (_, given) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&big)).await;
    assert_eq!(given["job"]["work"]["repo"], "acme/blog", "{given}");
    let (answer, _, limit) = held.await.unwrap();
    assert_eq!(answer["job"]["work"]["repo"], "acme/shop", "{answer}");
    assert!(!limit.is_over(), "given by srv_big's claim, not its hold running out: {:?}", limit.ran());
}

/// Two held servers wake each other only while there is something to hand out: a look that hands out nothing and queues
/// nothing is heard by nobody, though an app no server has room for waits all along.
#[tokio::test]
async fn a_look_that_hands_out_nothing_wakes_nobody_while_a_new_app_waits() {
    let state = state();
    let (app, held) = two_new_apps_and_srv_2_held(&state, 2).await;
    let heard = state.changes.hold(
        &team("team_default"),
        &ServerId::parse("srv_listens").unwrap(),
        HeldFor::Work,
        Duration::from_secs(1),
    );
    let hello = json!({"server": "srv_small", "memory_mb": 128});
    let small = key_of(&state, "team_default", "srv_small");
    let (_, given) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&small)).await;
    assert_eq!(given, json!({}));
    assert!(heard.again(None).await.is_none(), "nothing was heard until its hold ran out");
    assert_eq!(held.await.unwrap().0, json!({}));
}

/// The hold is measured on the control plane's clock as well as by the timer: time passed in one step (a test's clock,
/// or a machine back from sleep) answers the claim once anything wakes it, and the server calls in again.
#[tokio::test]
async fn a_held_claim_is_answered_once_the_clock_passes_its_hold_and_something_wakes_it() {
    let clock = std::sync::Arc::new(weft_adapter_fakes::ManualClock::at(1_000));
    let mut state = state();
    state.clock = clock.clone();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    let (etag, _) = routes(&app, &key).await;
    let held = claim(&app, &key, 20, &etag);
    subscribed(&state, "team_default").await;
    clock.advance(Duration::from_secs(21));
    state.changes.announce(None).await;
    let (answer, _, limit) = held.await.unwrap();
    assert_eq!(answer, json!({}));
    assert!(!limit.is_over(), "{:?}", limit.ran());
}

#[tokio::test]
async fn stopping_the_control_plane_answers_every_held_claim() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    let (etag, _) = routes(&app, &key).await;
    let held = claim(&app, &key, 20, &etag);
    subscribed(&state, "team_default").await;
    state.changes.close();
    let (answer, _, limit) = held.await.unwrap();
    assert_eq!(answer, json!({}));
    assert!(!limit.is_over(), "{:?}", limit.ran());
}

#[tokio::test]
async fn a_routing_table_carries_only_its_own_teams_bypass_tokens() {
    let state = state();
    let (app, key) = (router(state.clone()), key_for(&state, "team_default"));
    live_shop(&app, &key).await;
    call(&app, Method::POST, "/v1/projects/shop/bypass-tokens", Some(json!({})), Some(TOKEN)).await;
    let theirs = {
        let (login, _) = state.accounts().add_member(&team("team_other"), "octocat").await.unwrap();
        state
            .accounts()
            .issue_token(&team("team_other"), &weft_testkit::github_account(&login))
            .await
            .unwrap()
            .token
    };
    let blog = json!({"name": "blog", "repo": "other/blog"});
    call(&app, Method::POST, "/v1/projects", Some(blog), Some(&theirs)).await;
    let (status, made) =
        call(&app, Method::POST, "/v1/projects/blog/bypass-tokens", Some(json!({})), Some(&theirs)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, table) = routes(&app, &key).await;
    let projects: Vec<&str> =
        table["bypass"].as_array().unwrap().iter().map(|b| b["project"].as_str().unwrap()).collect();
    assert_eq!(projects.len(), 1, "{table}");
    assert!(!table.to_string().contains("blog"), "another team's token reached this team's routers: {table}");
    let (status, listed) =
        call(&app, Method::GET, "/v1/projects/shop/bypass-tokens", None, Some(TOKEN)).await;
    assert_eq!((status, listed["tokens"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)), "{listed}");
    let (status, _) = call(&app, Method::GET, "/v1/projects/shop/bypass-tokens", None, Some(&theirs)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another team does not see this team's tokens");
}

#[path = "held_claim_ahead_tests.rs"]
mod ahead;
#[path = "held_claim_apart_tests.rs"]
mod apart;
#[path = "held_claim_waits_tests.rs"]
mod waits;
