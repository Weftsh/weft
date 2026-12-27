//! `servers.weft_logs`: who a team's word is asked for, what it is told, and what it changes (decision 0939). Who may ask
//! at all is `callers.txt`'s.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tracing::Level;
use weft_domain::{ServerId, Standing, TeamId};
use weft_ports::ServerStore as _;

use super::router;
use super::team_tests::member_of;
use super::tests::{State, TOKEN, agent, call, state};
use crate::server_lines::ServerLines;

/// srv_1 has called in, on a control plane that sends its own lines from `level`, or sends none.
async fn with_a_server(level: Option<Level>) -> (State, Router) {
    let state = match level {
        Some(level) => state().with_server_lines(ServerLines::taken_from(level).0),
        None => state(),
    };
    let app = router(state.clone());
    assert_eq!(agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await.0, StatusCode::OK);
    (state, app)
}

async fn switch(app: &Router, token: &str, server: &str, to: &str) -> (StatusCode, Value) {
    let path = format!("/v1/servers/{server}/weft-logs");
    call(app, Method::PUT, &path, Some(json!({"weft_logs": to})), Some(token)).await
}

/// The switches of the first team that are on.
async fn on(state: &State) -> Vec<String> {
    let on = state.servers.sending_lines(&TeamId::first()).await.unwrap();
    on.iter().map(ServerId::to_string).collect()
}

#[tokio::test]
async fn says_from_which_level_lines_are_sent_and_the_same_when_asked_again() {
    for (level, which) in [
        (Level::ERROR, "(errors)"),
        (Level::WARN, "(warnings and errors)"),
        (Level::INFO, "(information, warnings and errors)"),
    ] {
        let (state, app) = with_a_server(Some(level)).await;
        for to in ["on", "off"] {
            let (status, first) = switch(&app, TOKEN, "srv_1", to).await;
            assert_eq!((status, &first["weft_logs"]), (StatusCode::OK, &json!(to == "on")), "{first}");
            assert_eq!(first["says"].as_str().unwrap().contains(which), to == "on", "{first}");
            assert_eq!(switch(&app, TOKEN, "srv_1", to).await, (StatusCode::OK, first));
            assert_eq!(on(&state).await, if to == "on" { vec!["srv_1"] } else { vec![] });
        }
    }
}

#[tokio::test]
async fn a_server_that_is_off_is_listed_as_before_and_one_that_is_on_says_so() {
    let (_, app) = with_a_server(Some(Level::WARN)).await;
    let listed = async || call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await.1[0].clone();
    let before = listed().await;
    assert_eq!(before.get("weft_logs"), None);
    switch(&app, TOKEN, "srv_1", "on").await;
    assert_eq!(listed().await["weft_logs"], json!(true));
    switch(&app, TOKEN, "srv_1", "off").await;
    assert_eq!(listed().await, before);
}

#[tokio::test]
async fn the_activity_log_tells_on_from_off() {
    let (_, app) = with_a_server(Some(Level::WARN)).await;
    for to in ["on", "off", "maybe"] {
        switch(&app, TOKEN, "srv_1", to).await;
    }
    let (_, log) = call(&app, Method::GET, "/v1/activity", None, Some(TOKEN)).await;
    let said = |entry: &Value| (entry["by"].clone(), entry["what"].clone(), entry["why"].clone());
    let what = "servers.weft_logs /v1/servers/srv_1/weft-logs";
    let entry = |why: &str| (json!("the operator's token"), json!(what), json!(why));
    let said: Vec<_> = log.as_array().unwrap().iter().map(said).collect();
    assert_eq!(said, [entry("switched off"), entry("switched on")], "newest first, and nothing refused");
}

/// The attack: a member of another team turns ours on, and learns from the answer whether we have such a server.
#[tokio::test]
async fn another_teams_server_is_refused_in_the_words_of_one_that_does_not_exist() {
    let (state, app) = with_a_server(Some(Level::WARN)).await;
    let theirs = member_of(&state, "team_other", "octocat").await;
    for to in ["on", "off"] {
        let (status, ours) = switch(&app, &theirs, "srv_1", to).await;
        let (_, nobodys) = switch(&app, &theirs, "srv_9", to).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{ours}");
        assert_eq!(ours.to_string().replace("srv_1", "srv_9"), nobodys.to_string());
    }
    assert_eq!(on(&state).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_server_that_never_called_in_is_refused_and_says_how_to_install_it() {
    let state = state().with_server_lines(ServerLines::taken_from(Level::WARN).0);
    let app = router(state.clone());
    let connect = Some(json!({"host": "203.0.113.10"}));
    let (_, connected) = call(&app, Method::POST, "/v1/servers", connect, Some(TOKEN)).await;
    let id = connected["id"].as_str().unwrap();
    for to in ["on", "off"] {
        let (status, refused) = switch(&app, TOKEN, id, to).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
        assert!(refused["message"].as_str().unwrap().contains("weft servers install"), "{refused}");
    }
    assert_eq!(on(&state).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_removed_server_stays_off() {
    let (state, app) = with_a_server(Some(Level::WARN)).await;
    switch(&app, TOKEN, "srv_1", "on").await;
    let id = ServerId::parse("srv_1").unwrap();
    assert!(state.servers.stand(&id, Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(state.servers.retire(&id).await.unwrap());
    let (status, refused) = switch(&app, TOKEN, "srv_1", "on").await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("connect it again"), "{refused}");
    assert_eq!(on(&state).await, Vec::<String>::new());
    assert_eq!(switch(&app, TOKEN, "srv_1", "off").await.0, StatusCode::OK, "it is off already");
}

#[tokio::test]
async fn a_control_plane_that_does_not_send_its_lines_switches_off_and_never_on() {
    let (state, app) = with_a_server(None).await;
    // Switched on while it did, and started again since without the setting.
    assert!(
        state.servers.send_lines(&TeamId::first(), &ServerId::parse("srv_1").unwrap(), true).await.unwrap()
    );
    let (status, refused) = switch(&app, TOKEN, "srv_1", "on").await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("WEFT_POSTHOG_LOGS=1"), "{refused}");
    assert_eq!(switch(&app, TOKEN, "srv_1", "off").await.0, StatusCode::OK);
    assert_eq!(on(&state).await, Vec::<String>::new());
}

/// A consent is given in so many words: what other settings take for a yes is none here.
#[tokio::test]
async fn only_on_and_off_are_taken() {
    let (state, app) = with_a_server(Some(Level::WARN)).await;
    for to in ["yes", "true", "ON", " on", "", "maybe"] {
        let (status, refused) = switch(&app, TOKEN, "srv_1", to).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
        assert_eq!(refused["message"], format!("`{to}` is not on or off"));
    }
    assert_eq!(on(&state).await, Vec::<String>::new());
}
