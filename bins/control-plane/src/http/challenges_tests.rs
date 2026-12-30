//! `PUT` and `DELETE /v1/agent/challenges` (decision 0101): a value is answered once the names loop has published
//! it, and taken down once taken back; and only where the previews wildcard is offered, to the operator's own team.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryDns;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};
use weft_testkit::time_that_ran::Limit;

use super::super::tests::{AGENT_TOKEN, State, call, state};

const AT: &str = "_acme-challenge.preview.test";

fn value(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

fn asked(server: &str, name: &str, value: &str) -> Value {
    json!({"server": server, "name": name, "value": value})
}

/// The state with its names loop running over a DNS in memory, as `main` starts it where names are published.
fn publishing(state: &State) -> axum::Router {
    tokio::spawn(crate::names::run(state.clone(), MemoryDns::default(), false, Duration::ZERO));
    super::super::router(state.clone())
}

async fn keep(app: &axum::Router, body: Value, token: &str) -> (StatusCode, Value) {
    call(app, Method::PUT, "/v1/agent/challenges", Some(body), Some(token)).await
}

fn published(state: &State) -> Vec<String> {
    let all = state.challenges_published.borrow();
    all.get(AT).map(|values| values.iter().cloned().collect()).unwrap_or_default()
}

#[tokio::test]
async fn answers_once_the_value_is_published_and_takes_it_down_once_taken_back() {
    let state = state();
    let app = publishing(&state);
    let (status, kept) = keep(&app, asked("srv_1", AT, &value('a')), AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!((kept["name"].as_str(), kept["value"].as_str()), (Some(AT), Some(value('a').as_str())));
    assert!(kept["until"].as_u64().is_some(), "{kept}");
    assert_eq!(published(&state), [value('a')], "answered only once the publisher has it");
    let (status, _) = keep(&app, asked("srv_2", AT, &value('b')), AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(published(&state), [value('a'), value('b')], "two servers prove the name side by side");
    let body = asked("srv_1", AT, &value('a'));
    let (status, _) = call(&app, Method::DELETE, "/v1/agent/challenges", Some(body), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let mut watching = state.challenges_published.subscribe();
    let gone = |all: &weft_domain::Challenges| all.get(AT).is_some_and(|v| !v.contains(&value('a')));
    let waited = Limit::of(Duration::from_secs(10)).wait_for(watching.wait_for(gone)).await;
    assert!(waited.is_ok(), "the next pass takes it down");
    assert_eq!(published(&state), [value('b')], "and leaves the other server's");
}

#[tokio::test]
async fn refuses_every_value_where_the_wildcard_is_not_offered() {
    // Names published nowhere: the loop never started.
    let state = state();
    let app = super::super::router(state.clone());
    let (status, body) = keep(&app, asked("srv_1", AT, &value('a')), AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // Open to sign-up, or turned off by the operator.
    for change in [|s: &mut State| s.open_sign_up = true, |s: &mut State| s.preview_wildcard = false] {
        let mut state = state.clone();
        state.names_published.store(true, Ordering::Relaxed);
        change(&mut state);
        let app = super::super::router(state.clone());
        let (status, body) = keep(&app, asked("srv_1", AT, &value('a')), AGENT_TOKEN).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
        assert_eq!(table.get("wildcard"), None, "{table}");
    }
}

#[tokio::test]
async fn refuses_another_teams_server_and_a_server_acting_as_another() {
    let state = state();
    let app = publishing(&state);
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let outsider = keys.issue(&TeamId::parse("team_other").unwrap(), &ServerId::parse("srv_9").unwrap());
    let (status, body) = keep(&app, asked("srv_9", AT, &value('a')), &outsider).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a wildcard every team proved would answer as every team: {body}"
    );
    let mine = keys.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let (status, body) = keep(&app, asked("srv_2", AT, &value('a')), &mine).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(published(&state), Vec::<String>::new());
    let (status, body) = keep(&app, asked("srv_1", AT, &value('a')), &mine).await;
    assert_eq!(status, StatusCode::OK, "its own key, as itself: {body}");
}

#[tokio::test]
async fn refuses_any_other_name_and_anything_that_is_not_a_challenges_value() {
    let state = state();
    let app = publishing(&state);
    let elsewhere = asked("srv_1", "_acme-challenge.weft.test", &value('a'));
    let (status, body) = keep(&app, elsewhere, AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "production's names are not proved this way: {body}");
    let (status, body) = keep(&app, asked("srv_1", AT, "v=spf1 include:example.com"), AGENT_TOKEN).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(published(&state), Vec::<String>::new());
}

#[tokio::test]
async fn the_routing_table_offers_the_wildcard_to_the_operators_team() {
    let state = state();
    let app = publishing(&state);
    let (status, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(table["wildcard"], "*.preview.test");
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let outsider = keys.issue(&TeamId::parse("team_other").unwrap(), &ServerId::parse("srv_9").unwrap());
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(&outsider)).await;
    assert_eq!(table.get("wildcard"), None, "{table}");
}
