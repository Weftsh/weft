//! `projects.stop` and `projects.start` as people and programs ask for them (decision 1829): who may, what each answers, and
//! what is left as it was.

use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryChangeFeed;
use weft_domain::{Project, TeamId};
use weft_ports::ChangeFeed;
use weft_testkit::block_on;

use super::super::app_key_tests::{claimed_env_in, key_in};
use super::super::scope_attack_tests::agent_token;
use super::super::team_tests::member_of;
use super::super::tests::{State, TOKEN, agent, authed, call, state};
use super::*;

const STOP: &str = "/v1/projects/shop/stop";
const START: &str = "/v1/projects/shop/start";
const REFUSED: &str =
    "only a person or the operator stops or starts a project, never an agent token or an app's key";

/// `shop`, whose first deploy a server builds, and that build's own key.
async fn shop() -> (Router, State, String) {
    let state = state();
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    (app, state, key_in(&env))
}

async fn project(state: &State) -> Project {
    state.projects().get(&TeamId::first(), "shop").await.unwrap()
}

async fn done(app: &Router, path: &str) -> Value {
    let (status, answer) = authed(app, Method::POST, path, None).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, authed(app, Method::GET, "/v1/projects/shop", None).await.1, "the project's view");
    answer
}

#[tokio::test]
async fn a_member_stops_and_starts_a_project_and_its_servers_are_told_of_each_once_it_is_so() {
    let (_, mut state, _) = shop().await;
    let feed = MemoryChangeFeed::default();
    state.changes = crate::changes::Changes::shared(feed.clone()).await.unwrap();
    let app = super::super::router(state.clone());
    let ana = member_of(&state, TeamId::first().as_str(), "ana").await;
    let told: Arc<Mutex<Vec<bool>>> = Arc::default();
    let (projects, heard) = (state.projects.clone(), told.clone());
    let hears = Arc::new(move |_| {
        let stopped = block_on(projects.list(&TeamId::first())).unwrap()[0].stopped.is_some();
        heard.lock().unwrap().push(stopped);
    });
    let _listens = feed.listen(hears).await.unwrap();
    for (path, stopped) in [(STOP, true), (START, false)] {
        let (status, answer) = call(&app, Method::POST, path, None, Some(&ana)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["stopped"]["by"].as_str(), stopped.then_some("ana"), "{answer}");
        state.changes.all_told().await;
        assert_eq!(std::mem::take(&mut *told.lock().unwrap()), [stopped], "{path}");
    }
}

#[tokio::test]
async fn stopping_once_more_and_starting_what_runs_change_nothing_and_succeed() {
    let (app, state, _) = shop().await;
    let ran = project(&state).await;
    assert_eq!(done(&app, START).await.get("stopped"), None);
    assert_eq!(project(&state).await, ran);
    let first = done(&app, STOP).await;
    assert_eq!(done(&app, STOP).await, first);
    assert_eq!(done(&app, START).await.get("stopped"), None);
}

/// `StartedOnPurpose` in `specs/tla/ProjectStop.tla`: only a deploy asked for since the last stop starts the app.
#[tokio::test]
async fn a_stop_after_a_deploy_was_asked_for_keeps_that_deploy_from_starting_the_app() {
    let (app, state, _) = shop().await;
    done(&app, STOP).await;
    let deploy = Some(json!({"commit": "d".repeat(40)}));
    let (_, asked) = authed(&app, Method::POST, "/v1/projects/shop/deployments", deploy).await;
    let starts_with = |project: Project| project.stopped.unwrap().starts_with.map(|id| id.to_string());
    assert_eq!(starts_with(project(&state).await).as_deref(), asked["id"].as_str());
    done(&app, STOP).await;
    assert_eq!(starts_with(project(&state).await), None);
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(claimed["job"], Value::Null, "no server is handed its build");
    assert!(project(&state).await.stopped.is_some());
}

#[tokio::test]
async fn an_agent_token_is_refused_both_whatever_it_reaches() {
    let (app, state, _) = shop().await;
    for reach in ["previews", "production"] {
        refused_both(&app, &state, &agent_token(&app, reach).await).await;
    }
}

#[tokio::test]
async fn an_apps_key_is_refused_both() {
    let (app, state, key) = shop().await;
    refused_both(&app, &state, &key).await;
}

/// Whoever holds `token` is refused a stop as the app runs, and a start as it is stopped.
async fn refused_both(app: &Router, state: &State, token: &str) {
    for (path, other) in [(STOP, START), (START, STOP)] {
        done(app, other).await;
        let before = project(state).await;
        let (status, answer) = call(app, Method::POST, path, None, Some(token)).await;
        assert_eq!((status, &answer["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{path}");
        assert_eq!(answer["message"], REFUSED, "{path}");
        assert_eq!(project(state).await, before, "{path}");
    }
}

#[tokio::test]
async fn another_teams_project_and_one_that_does_not_exist_are_not_found_alike() {
    let (app, state, _) = shop().await;
    let theirs = member_of(&state, "team_other", "octocat").await;
    let before = project(&state).await;
    for path in [STOP, START] {
        let nothing = path.replace("shop", "nope");
        for (path, token, name) in [(path, theirs.as_str(), "shop"), (&nothing, TOKEN, "nope")] {
            let (status, answer) = call(&app, Method::POST, path, None, Some(token)).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {answer}");
            assert_eq!(answer["message"], format!("no project called {name}"), "{path}");
        }
    }
    assert_eq!(project(&state).await, before);
}

#[tokio::test]
async fn a_project_that_is_taken_down_can_be_stopped_and_is_not_started_until_it_is_put_back() {
    let (app, state, _) = shop().await;
    let takedown = "/v1/abuse/takedowns/shop";
    authed(&app, Method::POST, takedown, Some(json!({"reason": "Phishing"}))).await;
    done(&app, STOP).await;
    let (status, answer) = authed(&app, Method::POST, START, None).await;
    let why = weft_application::takedown_refusal(&*state.reports, &project(&state).await).await.unwrap();
    assert_eq!((status, answer["message"].as_str()), (StatusCode::FORBIDDEN, why.as_deref()));
    assert!(project(&state).await.stopped.is_some());
    authed(&app, Method::DELETE, takedown, None).await;
    assert!(project(&state).await.stopped.is_some(), "put back, it is still stopped");
    done(&app, START).await;
}
