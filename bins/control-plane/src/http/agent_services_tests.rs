//! Which server is told of a service and of its password, and what a server's word on one changes.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_application::marketplace::password_context;
use weft_domain::marketplace::{MarketplaceService, TemplateId, catalog_entry};
use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
use weft_ports::{ActivityStore, MarketplaceStore, ServerStore};
use weft_testkit::marketplace_store::service;
use weft_testkit::traced_through;

use super::super::router;
use super::super::tests::{AGENT_TOKEN, State, authed, call, state};

#[path = "agent_services_last_backup_tests.rs"]
mod last_backup;
#[path = "agent_services_work_tests.rs"]
mod work;

const PATH: &str = "/v1/agent/services";
const PASSWORD: &str = "made-up-password";
const OURS: &str = "team_default";

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn key(state: &State, team: &str, id: &str) -> String {
    ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::parse(team).unwrap(), &server(id))
}

/// `named` on the server `on`, not started yet, with the id `svc_<named>`.
fn on(state: &State, team: &str, named: &str, on: &str) -> MarketplaceService {
    let made = service(team, named, &format!("svc_{named}"));
    let sealed_password = state.sealer.seal(PASSWORD, &password_context(&made.id));
    MarketplaceService {
        server: Some(server(on)),
        image: Some("postgres:16@sha256:0f".to_owned()),
        memory_mb: Some(700),
        sealed_password,
        ..made
    }
}

/// `srv_1` and `srv_2` of the first team, with `db` and `cache` on `srv_1` and `far` on `srv_2`, and `srv_9` of another
/// with `theirs`.
async fn servers_with_services() -> (State, Router) {
    let state = state();
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
    for (team, id) in [(OURS, "srv_1"), (OURS, "srv_2"), ("team_other", "srv_9")] {
        let team = TeamId::parse(team).unwrap();
        state.servers.called(&server(id), &team, &report, Timestamp::from_millis(1)).await.unwrap();
    }
    let placed = [(OURS, "db", "srv_1"), (OURS, "cache", "srv_1"), (OURS, "far", "srv_2")];
    for (team, named, id) in placed.into_iter().chain([("team_other", "theirs", "srv_9")]) {
        state.marketplace.create(on(&state, team, named, id)).await.unwrap();
    }
    (state.clone(), router(state))
}

async fn asked(app: &Router, key: &str) -> Value {
    let (status, answer) = call(app, Method::GET, PATH, None, Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer
}

fn ids(answer: &Value) -> Vec<&str> {
    answer["services"].as_array().into_iter().flatten().map(|one| one["id"].as_str().unwrap()).collect()
}

/// `id` says `services`, and how many of them were on one of its own.
async fn says(app: &Router, key: &str, id: &str, services: Value) -> u64 {
    let report = json!({"server": id, "services": services});
    let (status, answer) = call(app, Method::POST, PATH, Some(report), Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer["kept"].as_u64().unwrap()
}

/// The status and the detail `weft marketplace show` has of the first team's service.
async fn shown(app: &Router, named: &str) -> (String, Option<String>) {
    let (_, view) = authed(app, Method::GET, &format!("/v1/marketplace/services/{named}"), None).await;
    let text = |field: &str| view[field].as_str().map(str::to_owned);
    (text("status").unwrap(), text("detail"))
}

fn stands(status: &str, detail: Option<&str>) -> (String, Option<String>) {
    (status.to_owned(), detail.map(str::to_owned))
}

#[tokio::test]
async fn a_server_is_told_its_own_services_as_their_template_runs_them() {
    let (state, app) = servers_with_services().await;
    let told = asked(&app, &key(&state, OURS, "srv_1")).await;
    assert_eq!(ids(&told), ["svc_cache", "svc_db"]);
    let runtime = catalog_entry(&TemplateId::parse("neon").unwrap()).unwrap().runtime.as_ref().unwrap();
    let files: serde_json::Map<_, _> =
        runtime.files.iter().map(|file| (file.path.to_owned(), json!(file.contents))).collect();
    let db = json!({
        "id": "svc_db", "name": "db", "image": "postgres:16@sha256:0f", "command": runtime.command,
        "variables": {"POSTGRES_PASSWORD": PASSWORD, "POSTGRES_INITDB_ARGS": "--auth-host=scram-sha-256"},
        "files": files, "data": "/var/lib/postgresql/data", "port": 5432,
        "check": {"by": "tcp", "port": 5432}, "limits": {"memory_mb": 700, "cpu_millis": 1000, "pids": 256},
    });
    assert_eq!(told["services"][1], db);

    // Where its server listens for it is not where it listens in its container.
    says(&app, &key(&state, OURS, "srv_1"), "srv_1", json!([running("svc_db")])).await;
    assert_eq!(asked(&app, &key(&state, OURS, "srv_1")).await["services"][1], db);
}

/// One from before services kept their image and their memory.
#[tokio::test]
async fn a_service_that_keeps_no_image_and_no_memory_has_its_templates() {
    let (state, app) = servers_with_services().await;
    let old = MarketplaceService { image: None, memory_mb: None, ..on(&state, OURS, "old", "srv_2") };
    state.marketplace.create(old).await.unwrap();
    let told = asked(&app, &key(&state, OURS, "srv_2")).await;
    let old = &told["services"][1];
    assert_eq!((&old["image"], &old["limits"]["memory_mb"]), (&json!("postgres:16-alpine"), &json!(512)));
}

#[tokio::test]
async fn no_other_server_is_told_of_a_service_nor_of_one_to_remove() {
    let (state, app) = servers_with_services().await;
    authed(&app, Method::DELETE, "/v1/marketplace/services/cache", None).await;
    let told = asked(&app, &key(&state, OURS, "srv_1")).await;
    assert_eq!((ids(&told), &told["deleted"]), (vec!["svc_db"], &json!(["svc_cache"])));
    for (team, id, own) in [(OURS, "srv_2", "svc_far"), ("team_other", "srv_9", "svc_theirs")] {
        let told = asked(&app, &key(&state, team, id)).await;
        assert_eq!((ids(&told), told.get("deleted")), (vec![own], None), "{id}");
    }
    // A key of another team's that names this team's server, and one that asks for another than its own.
    assert_eq!(asked(&app, &key(&state, "team_other", "srv_2")).await, json!({}));
    let named = format!("{PATH}?server=srv_1");
    let (status, answer) = call(&app, Method::GET, &named, None, Some(&key(&state, OURS, "srv_2"))).await;
    assert_eq!((status, answer.get("services")), (StatusCode::FORBIDDEN, None), "{answer}");
    assert_eq!(call(&app, Method::GET, &named, None, None).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_operators_token_is_told_of_the_server_it_names_and_of_no_other_teams() {
    let (state, app) = servers_with_services().await;
    assert_eq!(ids(&asked(&app, &key(&state, "team_other", "srv_9")).await), ["svc_theirs"]);
    assert_eq!(asked(&app, AGENT_TOKEN).await, json!({}), "it names none");
    for (id, own) in [("srv_2", vec!["svc_far"]), ("srv_9", vec![])] {
        let path = format!("{PATH}?server={id}");
        let (status, told) = call(&app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        assert_eq!((status, ids(&told)), (StatusCode::OK, own), "{id}");
    }
    let word = json!({"server": "srv_9", "services": [running("svc_theirs")]});
    let (status, _) = call(&app, Method::POST, PATH, Some(word), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

fn running(id: &str) -> Value {
    json!({"id": id, "state": {"is": "running", "port": 20001}})
}

#[tokio::test]
async fn a_service_is_shown_from_its_start_to_its_end_as_its_server_says() {
    let (state, app) = servers_with_services().await;
    let key = key(&state, OURS, "srv_1");
    let starting = |step: &str| json!({"is": "starting", "step": step});
    let held_up = json!({"is": "starting", "step": "fetching_image", "why": "the disk is 97% full"});
    for (said, shows) in [
        (starting("fetching_image"), stands("provisioning", Some("fetching its image"))),
        (held_up, stands("provisioning", Some("fetching its image: the disk is 97% full"))),
        (starting("starting"), stands("provisioning", Some("starting"))),
        (json!({"is": "running", "port": 20001}), stands("running", None)),
        // `TRANSITIONS` has no such step.
        (json!({"is": "failed", "why": "late"}), stands("running", None)),
        (starting("starting"), stands("running", None)),
        (json!({"is": "stopped", "why": "it ended with 137"}), stands("stopped", Some("it ended with 137"))),
        (json!({"is": "running", "port": 20002}), stands("running", None)),
    ] {
        assert_eq!(says(&app, &key, "srv_1", json!([{"id": "svc_db", "state": said}])).await, 1, "{said}");
        assert_eq!(shown(&app, "db").await, shows, "{said}");
    }
    let (_, view) = authed(&app, Method::GET, "/v1/marketplace/services/db", None).await;
    assert_eq!((&view["server"], &view["port"]), (&json!("srv_1"), &json!(20002)));
    let failed = json!([{"id": "svc_cache", "state": {"is": "failed", "why": "it never listened"}}]);
    says(&app, &key, "srv_1", failed).await;
    assert_eq!(shown(&app, "cache").await, stands("failed", Some("it never listened")));
}

/// An agent that waits for work is held until something of its team changes. Its servers say all their words again each
/// minute: were each such report news, every one of them would look again every time.
#[tokio::test]
async fn the_team_s_servers_hear_of_a_service_that_stands_otherwise_and_of_no_word_said_again() {
    let (state, app) = servers_with_services().await;
    let key = key(&state, OURS, "srv_1");
    let mut news = state.changes.subscribe_all();
    let stopped = json!({"id": "svc_db", "state": {"is": "stopped", "why": "it ended"}});
    let removed = json!({"id": "svc_cache", "state": {"is": "removed"}});
    authed(&app, Method::DELETE, "/v1/marketplace/services/cache", None).await;
    for (word, what) in [(running("svc_db"), "it runs"), (stopped, "it stopped"), (removed, "it is gone")] {
        news.mark_unchanged();
        says(&app, &key, "srv_1", json!([word])).await;
        assert!(news.has_changed().unwrap(), "{what}");
        news.mark_unchanged();
        says(&app, &key, "srv_1", json!([word])).await;
        assert!(!news.has_changed().unwrap(), "{what}, said again");
    }
}

/// Another server's service, another team's, one there is not, what is no id and a state from a later release, with a good
/// word after them.
#[tokio::test]
async fn a_word_that_counts_for_nothing_loses_no_other() {
    let (state, app) = servers_with_services().await;
    let words = json!([
        running("svc_far"), running("svc_none"), running("not an id"), running("svc_db"),
        {"id": "svc_theirs", "state": {"is": "removed"}},
        {"id": "svc_cache", "state": {"is": "moving", "to": "srv_2"}},
    ]);
    assert_eq!(says(&app, &key(&state, OURS, "srv_1"), "srv_1", words).await, 1);
    assert_eq!(shown(&app, "db").await.0, "running");
    for named in ["far", "cache"] {
        assert_eq!(shown(&app, named).await, stands("provisioning", None), "{named}");
    }
    let theirs = state.marketplace.of_team(&TeamId::parse("team_other").unwrap()).await.unwrap();
    assert_eq!(
        theirs,
        [on(&state, "team_other", "theirs", "srv_9")]
            .map(|one| MarketplaceService { sealed_password: theirs[0].sealed_password.clone(), ..one })
    );
}

/// `DeletedStaysDeleted` and `ForgottenIsGone` in `specs/tla/ServiceRuns.tla`, at the routes.
#[tokio::test]
async fn a_deleted_service_is_named_until_its_own_server_says_removed_and_no_late_word_makes_it_again() {
    let (state, app) = servers_with_services().await;
    let (own, other) = (key(&state, OURS, "srv_1"), key(&state, OURS, "srv_2"));
    authed(&app, Method::DELETE, "/v1/marketplace/services/db", None).await;
    let removed = json!([{"id": "svc_db", "state": {"is": "removed"}}]);
    assert_eq!(says(&app, &own, "srv_1", json!([running("svc_db")])).await, 0);
    assert_eq!(says(&app, &other, "srv_2", removed.clone()).await, 0);
    let (status, _) = authed(&app, Method::GET, "/v1/marketplace/services/db", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(asked(&app, &own).await["deleted"], json!(["svc_db"]));
    // Its server cannot forget one that is kept.
    let kept = json!([{"id": "svc_cache", "state": {"is": "removed"}}]);
    assert_eq!(says(&app, &own, "srv_1", kept).await, 0);
    assert_eq!(says(&app, &own, "srv_1", removed).await, 1);
    let told = asked(&app, &own).await;
    assert_eq!((ids(&told), told.get("deleted")), (vec!["svc_cache"], None));
}

/// One with a password that does not open, and one whose template the catalog has no more.
#[tokio::test]
async fn a_service_that_cannot_be_started_is_named_with_why_and_the_others_as_usual() {
    let (state, app) = servers_with_services().await;
    let closed = MarketplaceService { sealed_password: vec![9, 9, 9], ..on(&state, OURS, "closed", "srv_1") };
    let gone = TemplateId::parse("no-such-template").unwrap();
    let gone = MarketplaceService { template: gone, ..on(&state, OURS, "gone", "srv_1") };
    for service in [closed, gone] {
        state.marketplace.create(service).await.unwrap();
    }
    let told = asked(&app, &key(&state, OURS, "srv_1")).await;
    assert_eq!(ids(&told), ["svc_cache", "svc_closed", "svc_db", "svc_gone"]);
    let why: Vec<_> = (0..4).map(|n| told["services"][n]["cannot_start"].as_str()).collect();
    let unknown = "Weft's catalog no longer says how it is run";
    assert_eq!(why, [None, Some("its password no longer opens"), None, Some(unknown)]);
    assert_eq!(told["services"][2]["variables"]["POSTGRES_PASSWORD"], PASSWORD);
    assert_eq!(told["services"][1].get("variables"), None);
    assert_eq!(
        told["services"][1]["check"],
        json!({"by": "tcp", "port": 5432}),
        "one that runs is looked at yet"
    );
    assert_eq!(told.get("deleted"), None);
}

#[tokio::test]
async fn no_password_and_no_variables_value_is_in_a_log_line_an_error_or_the_activity() {
    let (state, app) = servers_with_services().await;
    let closed = MarketplaceService { sealed_password: vec![9, 9, 9], ..on(&state, OURS, "closed", "srv_1") };
    state.marketplace.create(closed).await.unwrap();
    let (own, other) = (key(&state, OURS, "srv_1"), key(&state, OURS, "srv_2"));
    for named in ["db", "cache"] {
        work::backs_up_to_a_bucket(&state, named).await;
    }
    let all = async {
        for named in ["db", "cache"] {
            work::begins(&app, named, "backups", None).await;
        }
        let told = asked(&app, &own).await.to_string();
        assert!(told.contains(PASSWORD) && told.contains(work::BUCKET_SECRET), "{told}");
        work::loses_its_key(&state, "cache").await;
        asked(&app, &own).await;
        assert!(work::backup(&app, "cache").await["detail"].as_str().unwrap().contains("no longer opens"));
        says(&app, &own, "srv_1", json!([running("svc_db"), running("svc_far")])).await;
        let refused = [
            (Method::GET, format!("{PATH}?server=srv_1"), None),
            (Method::GET, format!("{PATH}?server=%20"), None),
            (
                Method::POST,
                PATH.to_owned(),
                Some(json!({"server": "srv_1", "services": [running("svc_db")]})),
            ),
            (Method::POST, PATH.to_owned(), Some(json!({"server": "srv_2", "services": [{"id": 1}]}))),
        ];
        let mut errors = String::new();
        for (method, path, body) in refused {
            let (status, answer) = call(&app, method, &path, body, Some(&other)).await;
            assert!(status.is_client_error(), "{path}: {status}");
            errors += &answer.to_string();
        }
        errors
    };
    let (errors, lines) = traced_through(all).await;
    let activity = state.activity.recent(&TeamId::first(), 100).await.unwrap();
    let on_srv_1 = state.marketplace().on_server(&TeamId::first(), &server("srv_1")).await.unwrap();
    let lines = format!("{lines:?}");
    assert!(lines.contains("svc_closed"), "what cannot be started is said: {lines}");
    for (what, text) in [
        ("an error", errors),
        ("a log line", lines),
        ("the activity", format!("{activity:?}")),
        ("what a line could print", format!("{on_srv_1:?}")),
    ] {
        for secret in [PASSWORD, "--auth-host", work::BUCKET_SECRET] {
            assert!(!text.contains(secret), "{what} has {secret}: {text}");
        }
    }
}
