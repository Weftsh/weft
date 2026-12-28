//! What a project says of its stop, and what makes it say so: its servers' words (`POST /v1/agent/apps`). "stopped" is a
//! promise that people start another worker on, so these hold the code to `specs/tla/ProjectStop.tla`: `StoppedIsTrue`
//! (whoever may still run the app is waited for), `OwnWord` (only a server's own word about this very stop counts,
//! `ProjectStopMC.must-fail-unnumbered.cfg`) and `SaysSo` (then the project says so).

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_domain::{AgentReport, BuildEnd, Project, RevisionId, ServerId, Standing, Stop, TeamId, Timestamp};
use weft_ports::{Clock, ProjectStore, ServerStore};
use weft_testkit::project_store::project;

use super::tests::{State, agent, authed, call, state};

/// When `shop` was stopped, for the third time.
const STOPPED_AT: Timestamp = Timestamp::from_millis(1_000_000_000);
const NUMBER: u64 = 3;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// A control plane whose first team has the servers `web-1` and `web-2`, and stopped `shop` as both had just called.
async fn plane() -> (Router, State, Arc<ManualClock>) {
    let (state, clock) = servers().await;
    state.projects.create(stopped("prj_shop", TeamId::first().as_str(), "shop")).await.unwrap();
    (super::router(state.clone()), state, clock)
}

/// The same before there is a project.
async fn servers() -> (State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(STOPPED_AT.as_millis()));
    let mut state = state();
    state.clock = clock.clone();
    for id in ["web-1", "web-2"] {
        calls(&state, id).await;
    }
    (state, clock)
}

async fn calls(state: &State, id: &str) {
    let report = AgentReport::new("0.3.0", Some(8_192));
    assert!(state.servers.seen(&server(id), &TeamId::first(), &report, state.clock.now()).await.unwrap());
}

fn stopped(id: &str, team: &str, name: &str) -> Project {
    let stop = Stop {
        number: NUMBER,
        by: "octocat".to_owned(),
        at: STOPPED_AT,
        starts_with: None,
        waits: ["web-1", "web-2"].map(server).into(),
    };
    Project { stopped: Some(stop), ..project(id, team, name) }
}

/// `from` says that nothing runs there any more of `project`, stopped for the `number`th time.
async fn ended(app: &Router, from: &str, project: &str, number: u64) {
    let word = json!({"server": from, "apps": [], "stopped": [{"project": project, "number": number}]});
    let (status, answer) = agent(app, "/v1/agent/apps", word).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({"kept": 0})));
}

/// `stopped` of `shop`, which `projects.get` and `projects.list` say alike.
async fn said(app: &Router) -> Value {
    let (status, shop) = authed(app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    let (_, list) = authed(app, Method::GET, "/v1/projects", None).await;
    assert_eq!(list, json!([shop]));
    shop.get("stopped").cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_project_is_stopping_until_each_server_said_that_nothing_of_it_runs_and_then_stopped() {
    let (app, state, clock) = plane().await;
    clock.advance(Duration::from_secs(60));
    calls(&state, "web-1").await;
    clock.advance(Duration::from_secs(12));
    let (first, at) = (STOPPED_AT.as_millis(), STOPPED_AT.as_millis() + 60_000);
    assert_eq!(
        said(&app).await,
        json!({
            "state": "stopping", "by": "octocat", "at": first,
            "waits_for": [{"server": "web-2", "last_seen": first}, {"server": "web-1", "last_seen": at}],
            "said": "shop is being stopped by octocat: web-2 (last heard from 1 minute ago) and web-1 (last heard \
                     from 12 seconds ago) have not said yet that nothing of it runs",
        })
    );
    ended(&app, "web-2", "prj_shop", NUMBER).await;
    assert_eq!(
        said(&app).await,
        json!({
            "state": "stopping", "by": "octocat", "at": first,
            "waits_for": [{"server": "web-1", "last_seen": at}],
            "said": "shop is being stopped by octocat: web-1 has not said yet that nothing of it runs (last heard \
                     from 12 seconds ago)",
        })
    );
    ended(&app, "web-1", "prj_shop", NUMBER).await;
    clock.advance(Duration::from_secs(120));
    let done = json!({
        "state": "stopped", "by": "octocat", "at": first, "waits_for": [],
        "said": "shop was stopped by octocat 3 minutes ago, and nothing of it runs",
    });
    assert_eq!(said(&app).await, done);
    // Said again with every word, for as long as the server's table names the project.
    ended(&app, "web-1", "prj_shop", NUMBER).await;
    assert_eq!(said(&app).await, done);
}

#[tokio::test]
async fn a_word_about_another_stop_or_an_unknown_project_ends_nothing_and_the_rest_of_it_is_kept() {
    let (app, state, _) = plane().await;
    let before = said(&app).await;
    assert_eq!(before["waits_for"].as_array().map(Vec::len), Some(2), "{before}");
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let blog = state.projects().get(&TeamId::first(), "blog").await.unwrap();
    let (revision, _) = state.builds().deploy(&blog, "main", None).await.unwrap();
    let word = json!({
        "server": "web-1",
        "apps": [{"project": blog.id.as_str(), "revision": revision.id.as_str(), "state": "running"}],
        "stopped": [
            {"project": "prj_shop", "number": NUMBER - 1},
            {"project": "prj_shop", "number": NUMBER + 1},
            {"project": "prj_shop", "number": 0},
            {"project": blog.id.as_str(), "number": NUMBER},
            {"project": "prj_unknown", "number": NUMBER},
            {"project": "no id at all", "number": NUMBER},
        ],
    });
    let (status, kept) = agent(&app, "/v1/agent/apps", word).await;
    assert_eq!((status, kept), (StatusCode::OK, json!({"kept": 1})));
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["stopped"], before);
    let (_, shown) = authed(&app, Method::GET, "/v1/projects/blog", None).await;
    assert_eq!(shown.get("stopped"), None, "and one that is not stopped says nothing of it");
    let (_, list) = authed(&app, Method::GET, "/v1/projects/blog/deployments", None).await;
    assert_eq!(list[0]["app"]["state"], "running");
}

#[tokio::test]
async fn only_a_server_of_the_projects_own_team_is_heard() {
    let (app, state, _) = plane().await;
    // Another team's server, and the project of that team waits for one of the same name.
    let other = TeamId::parse("team_other").unwrap();
    let theirs = stopped("prj_theirs", other.as_str(), "shop");
    state.projects.create(theirs.clone()).await.unwrap();
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&other, &server("web-1"));
    let word = json!({"server": "web-1", "apps": [], "stopped": [{"project": "prj_shop", "number": NUMBER}]});
    let before = said(&app).await;
    let (status, _) = call(&app, Method::POST, "/v1/agent/apps", Some(word), Some(&key)).await;
    assert_eq!((status, said(&app).await), (StatusCode::OK, before));
    ended(&app, "web-1", "prj_theirs", NUMBER).await;
    assert_eq!(state.projects.by_id(&theirs.id).await.unwrap().unwrap().stopped, theirs.stopped);
}

#[tokio::test]
async fn a_server_that_was_removed_is_waited_for_no_more_and_one_that_is_silent_is() {
    let (app, state, clock) = plane().await;
    clock.advance(Duration::from_secs(3 * 86_400));
    assert!(removed(&state, "web-2").await);
    let stopping = said(&app).await;
    assert_eq!(stopping["state"], "stopping", "it may run the app still, for as long as it is out of reach");
    assert_eq!(stopping["waits_for"], json!([{"server": "web-1", "last_seen": STOPPED_AT.as_millis()}]));
    assert!(stopping["said"].as_str().unwrap().ends_with("(last heard from 3 days ago)"), "{stopping}");
    assert!(removed(&state, "web-1").await);
    assert_eq!(said(&app).await["state"], "stopped");
}

/// As `servers.remove` leaves it.
async fn removed(state: &State, id: &str) -> bool {
    let (servers, id) = (&state.servers, server(id));
    servers.stand(&id, Standing::Active, Standing::Draining, false).await.unwrap()
        && servers.retire(&id).await.unwrap()
}

/// What a stop names that no server of the team has as its id may be one whose row this release cannot read.
#[tokio::test]
async fn a_server_that_is_not_known_is_waited_for() {
    let (state, _) = servers().await;
    let mut shop = stopped("prj_shop", TeamId::first().as_str(), "shop");
    shop.stopped.as_mut().unwrap().waits = [server("cannot-be-read")].into();
    state.projects.create(shop).await.unwrap();
    let stopping = said(&super::router(state)).await;
    assert_eq!(
        (&stopping["state"], &stopping["waits_for"]),
        (&json!("stopping"), &json!([{"server": "cannot-be-read"}]))
    );
}

#[tokio::test]
async fn names_the_deploy_that_starts_it_for_as_long_as_that_may_go_live() {
    let (state, _) = servers().await;
    let mut shop = stopped("prj_shop", TeamId::first().as_str(), "shop");
    let (revision, _) = state.builds().deploy(&shop, "main", None).await.unwrap();
    shop.stopped.as_mut().unwrap().starts_with = Some(revision.id.clone());
    state.projects.create(shop.clone()).await.unwrap();
    let app = super::router(state.clone());
    for server in ["web-1", "web-2"] {
        let stopping = said(&app).await;
        assert_eq!(
            (&stopping["state"], &stopping["starts_with"]),
            (&json!("stopping"), &json!(revision.id.as_str()))
        );
        assert!(stopping["said"].as_str().unwrap().ends_with(&starts(&revision.id)), "{stopping}");
        ended(&app, server, "prj_shop", NUMBER).await;
    }
    let done = said(&app).await;
    assert_eq!(done["state"], "stopped");
    let words =
        format!("shop was stopped by octocat just now, and nothing of it runs{}", starts(&revision.id));
    assert_eq!(done["said"], json!(words));
    // It failed: nothing starts the app now, and who waits for it has to know.
    let failed = BuildEnd::Failed("no Dockerfile".to_owned());
    state.deployments().finish(&shop.id, &revision.id, failed, Vec::new(), None, None).await.unwrap();
    let left = said(&app).await;
    assert_eq!((left.get("starts_with"), left["state"].as_str()), (None, Some("stopped")));
    assert!(left["said"].as_str().unwrap().ends_with("nothing of it runs"), "{left}");
}

fn starts(revision: &RevisionId) -> String {
    format!(". It starts once deployment {revision} is live")
}
