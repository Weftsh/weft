//! `POST /v1/agent/apps`, `app` on each deployment and `states` on each server (decision 0097): what a server says of
//! the apps it serves is read back while it is fresh, the more awake of two servers' words, and only for its own
//! team's projects and deployments.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::tests::{TOKEN, agent, authed, call, state};

/// A project `shop` with one deployment, served by a router whose clock is `clock`: the app, its id and the deployment's.
async fn shop(clock: &Arc<ManualClock>) -> (axum::Router, String, String, super::tests::State) {
    let mut state = state();
    state.clock = clock.clone();
    let app = super::super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, project) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    let id = |v: &Value| v["id"].as_str().unwrap().to_owned();
    (app, id(&project), id(&started), state)
}

fn said(project: &str, revision: &str, state: &str, last_visit: Option<u64>, after: Option<u64>) -> Value {
    json!({"project": project, "revision": revision, "state": state, "last_visit": last_visit,
           "freeze_after_seconds": after})
}

/// The `app` of the project's only deployment, as `deployments.list` answers.
async fn app_of(app: &axum::Router) -> Value {
    let (status, list) = authed(app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    list[0].get("app").cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_deployment_says_what_its_app_is_doing_and_when_an_idle_one_freezes() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    let apps = [said(&shop, &revision, "running", Some(1_000_000), Some(900))];
    let (status, kept) = agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(1)), "{kept}");
    assert_eq!(app_of(&app).await["state"], "running");
    // Ten minutes on, with nothing more said, the control plane tells the time left from the last visit.
    clock.advance(Duration::from_secs(10 * 60));
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!(
        app_of(&app).await,
        json!({"state": "idle", "server": "srv_1", "last_visit": 1_000_000, "freeze_after_seconds": 900,
               "freezes_in_seconds": 300})
    );
    let frozen = [said(&shop, &revision, "frozen", Some(1_000_000), Some(900))];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": frozen})).await;
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown.get("freezes_in_seconds")), (Some("frozen"), None));
}

#[tokio::test]
async fn a_servers_word_holds_three_minutes_and_then_says_nothing() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    let apps = [said(&shop, &revision, "frozen", Some(1_000_000), Some(900))];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    clock.advance(Duration::from_secs(170));
    // Its agent goes on calling, as one online does; it has only said nothing more of its apps.
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    assert_eq!(app_of(&app).await["state"], "frozen");
    let (_, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    assert_eq!(servers[0]["states"], json!({"frozen": 1}), "{servers}");
    clock.advance(Duration::from_secs(20));
    assert_eq!(app_of(&app).await, Value::Null, "three minutes on, the server has not said again");
    let (_, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    assert_eq!(servers[0].get("states"), None, "{servers}");
}

fn claim(server: &str) -> Value {
    json!({"server": server, "version": "0.3.0", "memory_mb": 2048})
}

#[tokio::test]
async fn a_server_gone_offline_says_nothing_of_the_apps_it_served() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    agent(&app, "/v1/agent/claim", claim("srv_2")).await;
    let running = [said(&shop, &revision, "running", Some(1_000_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_2", "apps": running})).await;
    // srv_2 fails, and its app starts again on srv_1, whose agent goes on calling: srv_2's last word, a minute and a
    // half old, is not what its app does now.
    clock.advance(Duration::from_secs(90));
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    let frozen = [said(&shop, &revision, "frozen", Some(1_000_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": frozen})).await;
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown["server"].as_str()), (Some("frozen"), Some("srv_1")));
    let (_, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    let of = |id: &str| servers.as_array().unwrap().iter().find(|s| s["id"] == id).cloned().unwrap();
    assert_eq!(of("srv_1")["states"], json!({"frozen": 1}), "{servers}");
    assert_eq!(
        (of("srv_2")["status"].as_str(), of("srv_2").get("states")),
        (Some("offline"), None),
        "{servers}"
    );
}

#[tokio::test]
async fn a_server_quiet_long_enough_to_fail_over_says_nothing_of_its_apps_while_still_online() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    agent(&app, "/v1/agent/claim", claim("srv_2")).await;
    let running = [said(&shop, &revision, "running", Some(1_000_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_2", "apps": running})).await;
    // srv_2 has been quiet as long as a failover waits (decision 0177), its app started again on srv_1, which says
    // it holds it frozen: srv_2 still reads online, but its word, more awake, is from before the failover took its
    // app.
    clock.advance(weft_domain::failover::FAIL_AFTER);
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    let frozen = [said(&shop, &revision, "frozen", Some(1_000_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": frozen})).await;
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown["server"].as_str()), (Some("frozen"), Some("srv_1")));
    let (_, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    let of = |id: &str| servers.as_array().unwrap().iter().find(|s| s["id"] == id).cloned().unwrap();
    assert_eq!(of("srv_1")["states"], json!({"frozen": 1}), "{servers}");
    assert_eq!(
        (of("srv_2")["status"].as_str(), of("srv_2").get("states")),
        (Some("online"), None),
        "{servers}"
    );
}

#[tokio::test]
async fn of_two_servers_serving_one_deployment_shows_the_one_that_runs_it() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    let running = [said(&shop, &revision, "running", Some(1_000_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_2", "apps": running})).await;
    let left = [said(&shop, &revision, "frozen", Some(900_000), None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": left})).await;
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown["server"].as_str()), (Some("running"), Some("srv_2")));
}

/// `srv_n`'s word that the app is in `state` and went over its memory: `last`, `limit_mb` and `times`.
async fn went_over(app: &axum::Router, server: &str, ids: [&str; 2], state: &str, over: [u64; 3]) {
    let mut apps = [said(ids[0], ids[1], state, None, None)];
    apps[0]["over_memory"] = json!({"last": over[0], "limit_mb": over[1], "times": over[2]});
    let (_, kept) = agent(app, "/v1/agent/apps", json!({"server": server, "apps": apps})).await;
    assert_eq!(kept["kept"].as_u64(), Some(1), "{kept}");
}

const DAY: u64 = 24 * 60 * 60 * 1000;

#[tokio::test]
async fn a_deployment_says_that_its_app_went_over_its_memory_until_a_day_after_it_last_did() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    let ids = [shop.as_str(), revision.as_str()];
    went_over(&app, "srv_1", ids, "running", [900_000, 128, 3]).await;
    let shown = app_of(&app).await;
    assert_eq!(shown["over_memory"], json!({"last": 900_000, "limit_mb": 128, "times": 3}));
    assert_eq!(shown["state"], "running", "it was started again");
    clock.advance(Duration::from_millis(DAY - 100_000 - 1));
    went_over(&app, "srv_1", ids, "running", [900_000, 128, 3]).await;
    assert_eq!(app_of(&app).await["over_memory"]["times"], 3);
    clock.advance(Duration::from_millis(1));
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown.get("over_memory")), (Some("running"), None));
}

#[tokio::test]
async fn a_word_of_no_limit_or_no_times_is_left_out_and_one_from_ahead_is_taken_as_now() {
    let (app, shop, revision, _) = shop(&Arc::new(ManualClock::at(1_000_000))).await;
    let ids = [shop.as_str(), revision.as_str()];
    for nothing in [[900_000, 0, 3], [900_000, 128, 0]] {
        went_over(&app, "srv_1", ids, "running", nothing).await;
        let shown = app_of(&app).await;
        assert_eq!((shown["state"].as_str(), shown.get("over_memory")), (Some("running"), None));
    }
    went_over(&app, "srv_1", ids, "running", [1_000_000 + DAY, 128, 3]).await;
    assert_eq!(app_of(&app).await["over_memory"]["last"], 1_000_000);
    // An agent from before says nothing of it: its word replaces the last one.
    let apps = [said(&shop, &revision, "running", None, None)];
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    let shown = app_of(&app).await;
    assert_eq!((shown["state"].as_str(), shown.get("over_memory")), (Some("running"), None));
}

#[tokio::test]
async fn of_two_servers_the_one_that_went_over_last_gives_the_limit_and_both_the_times() {
    let clock = Arc::new(ManualClock::at(DAY));
    let (app, shop, revision, _) = shop(&clock).await;
    let ids = [shop.as_str(), revision.as_str()];
    went_over(&app, "srv_1", ids, "running", [DAY - 9_000, 512, 2]).await;
    went_over(&app, "srv_2", ids, "frozen", [DAY - 4_000, 128, 3]).await;
    let shown = app_of(&app).await;
    assert_eq!(shown["server"], "srv_1", "the most awake says the rest");
    assert_eq!(shown["over_memory"], json!({"last": DAY - 4_000, "limit_mb": 128, "times": 5}));
    let of_srv_1 = json!({"last": DAY - 9_000, "limit_mb": 512, "times": 2});
    went_over(&app, "srv_2", ids, "frozen", [0, 128, 3]).await;
    assert_eq!(app_of(&app).await["over_memory"], of_srv_1, "a day old, it adds nothing");
    went_over(&app, "srv_2", ids, "frozen", [DAY - 4_000, 128, 3]).await;
    agent(&app, "/v1/agent/apps", json!({"server": "srv_2", "apps": []})).await;
    assert_eq!(app_of(&app).await["over_memory"], of_srv_1, "srv_2 serves it no more");
    went_over(&app, "srv_2", ids, "frozen", [DAY - 4_000, 128, 3]).await;
    clock.advance(Duration::from_secs(170));
    went_over(&app, "srv_1", ids, "running", [DAY - 9_000, 512, 2]).await;
    clock.advance(Duration::from_secs(20));
    assert_eq!(app_of(&app).await["over_memory"], of_srv_1, "srv_2's word is not fresh");
}

#[tokio::test]
async fn keeps_nothing_of_a_revision_not_the_projects_or_a_state_that_is_not_one() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, _) = shop(&clock).await;
    let apps = [
        said(&shop, "rev_madeup", "running", None, None),
        said(&shop, "not an id", "running", None, None),
        said("prj_madeup", &revision, "running", None, None),
        said(&shop, &revision, "asleep", None, None),
    ];
    let (_, kept) = agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!(kept["kept"].as_u64(), Some(0), "{kept}");
    assert_eq!(app_of(&app).await, Value::Null);
}

/// Both projects are the team's own, so only the pair says that a deployment is not the project's.
#[tokio::test]
async fn keeps_nothing_of_a_deployment_named_under_another_project_of_the_team() {
    let (app, shop, revision, _) = shop(&Arc::new(ManualClock::at(1_000_000))).await;
    let made = json!({"name": "blog", "repo": "acme/blog"});
    let (_, blog) = authed(&app, Method::POST, "/v1/projects", Some(made)).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/blog/deployments", None).await;
    let (blog, post) = (blog["id"].as_str().unwrap(), started["id"].as_str().unwrap());
    let apps = [
        said(blog, &revision, "running", None, None),
        said(&shop, post, "running", None, None),
        said(&shop, &revision, "frozen", None, None),
    ];
    let (_, kept) = agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!(kept["kept"].as_u64(), Some(1), "{kept}");
    assert_eq!(app_of(&app).await["state"], "frozen");
}

#[tokio::test]
async fn another_teams_server_says_nothing_of_this_teams_deployments() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let (app, shop, revision, state) = shop(&clock).await;
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let outsider = keys.issue(&TeamId::parse("team_other").unwrap(), &ServerId::parse("srv_9").unwrap());
    let body = json!({"server": "srv_9", "apps": [said(&shop, &revision, "frozen", None, None)]});
    let (status, kept) = call(&app, Method::POST, "/v1/agent/apps", Some(body), Some(&outsider)).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(0)));
    let (_, list) = call(&app, Method::GET, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    assert_eq!(list[0].get("app"), None);
    let mine = keys.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let as_another = json!({"server": "srv_2", "apps": []});
    let (status, _) = call(&app, Method::POST, "/v1/agent/apps", Some(as_another), Some(&mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a server's key sends as its own server alone");
}

/// What `servers.diagnose` answers of the hosts `srv_1`'s router spoke of, once its agent sends `tls`.
async fn diagnosed(tls: Vec<Value>) -> Vec<Value> {
    let (app, _, _, _) = shop(&Arc::new(ManualClock::at(1_000_000))).await;
    agent(&app, "/v1/agent/claim", claim("srv_1")).await;
    let report = json!({"server": "srv_1", "apps": [], "tls": tls});
    let (status, answer) = agent(&app, "/v1/agent/apps", report).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (_, diagnosis) = authed(&app, Method::GET, "/v1/servers/srv_1/diagnose", None).await;
    diagnosis.get("tls").and_then(Value::as_array).cloned().unwrap_or_default()
}

#[tokio::test]
async fn keeps_at_most_a_bounded_tls_word_from_a_server() {
    let addresses: Vec<String> =
        (0..40).map(|n| if n % 2 == 0 { format!("203.0.113.{n}") } else { "a name".repeat(5) }).collect();
    let mut tls: Vec<Value> = (0..900)
        .map(|n| json!({"host": format!("a{n:04}.example.com"), "state": "active", "not_after": 9_999_999_999_999_u64}))
        .collect();
    tls.extend((0..300).map(|n| {
        json!({"host": format!("w{n:04}.example.com"), "state": "waiting_dns", "detail": "é".repeat(600),
               "observed": addresses, "expected": addresses})
    }));
    let kept = diagnosed(tls).await;
    assert_eq!(kept.len(), 1000, "a server's word is held to a thousand hosts");
    let waiting: Vec<&Value> = kept.iter().filter(|host| host["state"] == "waiting_dns").collect();
    assert_eq!(waiting.len(), 300, "what is wrong is kept before what is well");
    for host in waiting {
        assert_eq!(host["detail"].as_str().map(|detail| detail.chars().count()), Some(500), "{host}");
        for said in ["observed", "expected"] {
            let said = host[said].as_array().unwrap();
            assert_eq!(said.len(), 16, "{host}");
            let parses = |a: &Value| a.as_str().is_some_and(|a| a.parse::<std::net::IpAddr>().is_ok());
            assert!(said.iter().all(parses), "{host}");
        }
    }
}
