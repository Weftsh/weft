//! `POST /v1/agent/disk` and `disk_writes` on each deployment (decision 0082): what servers measure is read back
//! summed, while it is fresh, and only for their own team's projects and deployments.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::tests::{TOKEN, agent, authed, call, project_with_builds, state};

async fn project_id(app: &axum::Router, name: &str) -> String {
    let (_, project) = authed(app, Method::GET, &format!("/v1/projects/{name}"), None).await;
    project["id"].as_str().unwrap().to_owned()
}

fn measure(project: &str, revision: &str, files: u64, places: &[&str]) -> Value {
    json!({"project": project, "revision": revision, "writes": {"files": files, "bytes": files * 100, "places": places}})
}

/// Each deployment's `disk_writes`, by id, as `deployments.list` answers.
async fn writes(app: &axum::Router) -> Vec<(String, Value)> {
    let (status, list) = authed(app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let list = list.as_array().unwrap().iter();
    list.map(|d| (d["id"].as_str().unwrap().to_owned(), d.get("disk_writes").cloned().unwrap_or(Value::Null)))
        .collect()
}

#[tokio::test]
async fn each_deployment_says_what_its_servers_measured_summed_and_one_server_takes_its_word_back() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let apps = [measure(&shop, &ids[0], 2, &["data/"]), measure(&shop, &ids[1], 0, &[])];
    let (status, kept) = agent(&app, "/v1/agent/disk", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(2)), "{kept}");
    let more = [measure(&shop, &ids[0], 1, &["db.sqlite3"])];
    agent(&app, "/v1/agent/disk", json!({"server": "srv_2", "apps": more})).await;
    let read = writes(&app).await;
    let first = &read.iter().find(|(id, _)| *id == ids[0]).unwrap().1;
    assert_eq!(first, &json!({"files": 3, "bytes": 300, "places": ["data/", "db.sqlite3"]}));
    let second = &read.iter().find(|(id, _)| *id == ids[1]).unwrap().1;
    assert_eq!(second, &Value::Null, "a deployment that wrote nothing says nothing");
    let gone = [measure(&shop, &ids[0], 0, &[])];
    agent(&app, "/v1/agent/disk", json!({"server": "srv_1", "apps": gone})).await;
    let first = writes(&app).await.into_iter().find(|(id, _)| *id == ids[0]).unwrap().1;
    assert_eq!(first, json!({"files": 1, "bytes": 100, "places": ["db.sqlite3"]}));
}

#[tokio::test]
async fn a_servers_word_holds_ten_minutes_and_then_says_nothing() {
    let mut state = state();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let app = super::super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let revision = started["id"].as_str().unwrap();
    let shop = project_id(&app, "shop").await;
    let apps = [measure(&shop, revision, 4, &["uploads/"])];
    agent(&app, "/v1/agent/disk", json!({"server": "srv_1", "apps": apps})).await;
    clock.advance(Duration::from_secs(9 * 60));
    assert_eq!(writes(&app).await[0].1["files"].as_u64(), Some(4));
    clock.advance(Duration::from_secs(2 * 60));
    assert_eq!(writes(&app).await[0].1, Value::Null, "eleven minutes on, the server has not said again");
}

#[tokio::test]
async fn keeps_nothing_for_a_revision_that_is_not_one_of_the_projects_deployments() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let apps = [
        measure(&shop, "rev_madeup", 9, &["x/"]),
        measure(&shop, "not an id", 9, &["x/"]),
        measure("prj_madeup", &ids[0], 9, &["x/"]),
        measure(&shop, &ids[0], 1, &["data/"]),
    ];
    let (_, kept) = agent(&app, "/v1/agent/disk", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!(kept["kept"].as_u64(), Some(1), "{kept}");
}

/// Both projects are the team's own, so only the pair says that a deployment is not the project's.
#[tokio::test]
async fn keeps_nothing_of_a_deployment_named_under_another_project_of_the_team() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/blog/deployments", None).await;
    let (shop, blog) = (project_id(&app, "shop").await, project_id(&app, "blog").await);
    let post = started["id"].as_str().unwrap();
    let apps = [
        measure(&blog, &ids[0], 5, &["x/"]),
        measure(&shop, post, 6, &["x/"]),
        measure(&shop, &ids[0], 7, &["data/"]),
        measure(&blog, post, 8, &["data/"]),
    ];
    let (_, kept) = agent(&app, "/v1/agent/disk", json!({"server": "srv_1", "apps": apps})).await;
    assert_eq!(kept["kept"].as_u64(), Some(2), "{kept}");
    assert_eq!(writes(&app).await[0].1["files"].as_u64(), Some(7));
}

#[tokio::test]
async fn another_teams_server_says_nothing_of_this_teams_deployments() {
    let state = state();
    let app = super::super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let shop = project_id(&app, "shop").await;
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let outsider = keys.issue(&TeamId::parse("team_other").unwrap(), &ServerId::parse("srv_9").unwrap());
    let apps = [measure(&shop, started["id"].as_str().unwrap(), 50, &["data/"])];
    let body = json!({"server": "srv_9", "apps": apps});
    let (status, kept) = call(&app, Method::POST, "/v1/agent/disk", Some(body), Some(&outsider)).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(0)));
    let (_, list) = call(&app, Method::GET, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    assert_eq!(list[0].get("disk_writes"), None);
    let mine = keys.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let as_another = json!({"server": "srv_2", "apps": []});
    let (status, _) = call(&app, Method::POST, "/v1/agent/disk", Some(as_another), Some(&mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a server's key sends as its own server alone");
}
