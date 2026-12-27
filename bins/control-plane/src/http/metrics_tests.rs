//! `metrics.get` and `POST /v1/agent/metrics` (decision 0054): what an agent sends is read back by minute, and
//! only for its own team's projects and their deployments.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::tests::{TOKEN, agent, authed, call, project_with_builds, state};

fn key_for(state: &crate::state::AppState<crate::state::InMemory>, team: &str, server: &str) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue(&TeamId::parse(team).unwrap(), &ServerId::parse(server).unwrap())
}

/// The minute the test control plane's clock is in: it reads one second past the epoch.
const NOW: u64 = 0;

async fn project_id(app: &axum::Router, name: &str) -> String {
    let (_, project) = authed(app, Method::GET, &format!("/v1/projects/{name}"), None).await;
    project["id"].as_str().unwrap().to_owned()
}

/// A second project of the team, `blog`, with a deployment: their ids.
async fn blog(app: &axum::Router) -> (String, String) {
    authed(app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let (_, started) = authed(app, Method::POST, "/v1/projects/blog/deployments", None).await;
    (project_id(app, "blog").await, started["id"].as_str().unwrap().to_owned())
}

fn minute(project: &str, revision: &str, at: u64, requests: u64) -> Value {
    json!({"project": project, "revision": revision, "minute": at, "totals": {
        "requests": requests, "ok": requests, "redirects": 0, "client_errors": 0, "server_errors": 0,
        "p50_us": 900, "p95_us": 4_000, "bytes_out": requests * 100, "memory_mb": 40}})
}

/// The requests of each minute read back, oldest first.
fn requests(view: &Value) -> Vec<(u64, u64)> {
    let minutes = view["minutes"].as_array().unwrap();
    minutes.iter().map(|m| (m["at"].as_u64().unwrap(), m["requests"].as_u64().unwrap())).collect()
}

#[tokio::test]
async fn reads_an_agents_minutes_by_minute_and_one_deployment_alone() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let (first, second) = (ids[0].as_str(), ids[1].as_str());
    let minutes = [minute(&shop, first, 0, 4), minute(&shop, first, 60_000, 2)];
    let (status, kept) =
        agent(&app, "/v1/agent/metrics", json!({"server": "srv_1", "minutes": minutes})).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(2)), "{kept}");
    let more = [minute(&shop, second, 60_000, 3)];
    agent(&app, "/v1/agent/metrics", json!({"server": "srv_2", "minutes": more})).await;
    let (status, view) = authed(&app, Method::GET, "/v1/projects/shop/metrics", None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(requests(&view), [(0, 4), (60_000, 5)]);
    let summed = &view["minutes"][1];
    assert_eq!((summed["memory_mb"].as_u64(), summed["p95_us"].as_u64()), (Some(80), Some(4_000)));
    let path = format!("/v1/projects/shop/metrics?deployment={second}");
    assert_eq!(requests(&authed(&app, Method::GET, &path, None).await.1), [(60_000, 3)]);
}

#[tokio::test]
async fn says_the_fullest_instance_of_production_and_of_the_previews_routed_now() {
    let (app, ids) =
        project_with_builds(&[("main", true), ("login", true), ("main", true), ("login", true)]).await;
    let shop = project_id(&app, "shop").await;
    let held = |revision: &str, at, used_mb, limit_mb| {
        let mut minute = minute(&shop, revision, at, 1);
        minute["totals"]["fullest"] = json!({"used_mb": used_mb, "limit_mb": limit_mb});
        minute
    };
    // The two builds each branch had first are routed no more: theirs are never the fullest.
    let [old, old_preview, live, preview] = [0, 1, 2, 3].map(|i| ids[i].as_str());
    let minutes = [
        held(old, 0, 511, 512),
        held(old_preview, 0, 255, 256),
        held(live, 0, 84, 512),
        held(live, 60_000, 80, 512),
        held(preview, 60_000, 61, 256),
    ];
    let read = async |query: &str| {
        let path = format!("/v1/projects/shop/metrics{query}");
        let (_, view) = authed(&app, Method::GET, &path, None).await;
        (view["fullest_production"].clone(), view["fullest_previews"].clone())
    };
    let before = [minute(&shop, live, 0, 1)];
    agent(&app, "/v1/agent/metrics", json!({"server": "srv_1", "minutes": before})).await;
    assert_eq!(read("").await, (Value::Null, Value::Null), "an agent of the release before measured none");
    agent(&app, "/v1/agent/metrics", json!({"server": "srv_1", "minutes": minutes})).await;
    let production = json!({"used_mb": 84, "limit_mb": 512, "at": 0});
    let previews = json!({"used_mb": 61, "limit_mb": 256, "at": 60_000});
    assert_eq!(read("").await, (production.clone(), previews.clone()));
    assert_eq!(read(&format!("?deployment={live}")).await, (production, Value::Null));
    assert_eq!(read(&format!("?deployment={preview}")).await, (Value::Null, previews));
    assert_eq!(read(&format!("?deployment={old}")).await, (Value::Null, Value::Null), "routed no more");
}

#[tokio::test]
async fn reads_no_metrics_through_a_project_the_deployment_is_not_of() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    for deployment in [ids[0].as_str(), "rev_unknown", "not an id"] {
        let path = format!("/v1/projects/blog/metrics?deployment={}", deployment.replace(' ', "%20"));
        let (status, answer) = authed(&app, Method::GET, &path, None).await;
        assert_eq!(
            (status, answer["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("not_found")),
            "{deployment}"
        );
    }
}

#[tokio::test]
async fn keeps_no_minutes_for_a_revision_that_is_not_one_of_the_projects_deployments() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let made_up = (0..5).map(|n| minute(&shop, &format!("rev_madeup{n}"), NOW, 1));
    let minutes: Vec<Value> =
        made_up.chain([minute(&shop, "not an id", NOW, 1), minute(&shop, &ids[0], NOW, 7)]).collect();
    let (_, kept) = agent(&app, "/v1/agent/metrics", json!({"server": "srv_1", "minutes": minutes})).await;
    assert_eq!(kept["kept"].as_u64(), Some(1));
}

/// Both projects are the team's own, so only the pair says that a deployment is not the project's.
#[tokio::test]
async fn keeps_no_minutes_of_a_deployment_named_under_another_project_of_the_team() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    let (shop, (blog, post)) = (project_id(&app, "shop").await, blog(&app).await);
    let minutes = [
        minute(&blog, &ids[0], NOW, 5),
        minute(&shop, &post, NOW, 6),
        minute(&shop, &ids[0], NOW, 7),
        minute(&blog, &post, NOW, 8),
    ];
    let (_, kept) = agent(&app, "/v1/agent/metrics", json!({"server": "srv_1", "minutes": minutes})).await;
    assert_eq!(kept["kept"].as_u64(), Some(2), "{kept}");
    for (name, its) in [("shop", 7), ("blog", 8)] {
        let (_, view) = authed(&app, Method::GET, &format!("/v1/projects/{name}/metrics"), None).await;
        assert_eq!(requests(&view), [(NOW, its)], "{name}");
    }
}

/// A server's clock decides nothing of what is kept: only this control plane's does.
#[tokio::test]
async fn a_minute_dated_ahead_is_not_kept_and_wipes_none_that_is() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let send = |at| json!({"server": "srv_1", "minutes": [minute(&shop, &ids[0], at, 7)]});
    agent(&app, "/v1/agent/metrics", send(NOW)).await;
    let year = 366 * 24 * 60 * 60_000;
    for ahead in [year, u64::MAX] {
        let (status, kept) = agent(&app, "/v1/agent/metrics", send(ahead)).await;
        assert_eq!((status, &kept["kept"]), (StatusCode::OK, &json!(0)));
    }
    let (_, view) = authed(&app, Method::GET, "/v1/projects/shop/metrics", None).await;
    assert_eq!(requests(&view), [(NOW, 7)]);
}

#[tokio::test]
async fn another_teams_server_adds_no_minutes_to_this_teams_project() {
    let state = state();
    let app = super::super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let shop = project_id(&app, "shop").await;
    let outsider = key_for(&state, "team_other", "srv_9");
    let minutes = [minute(&shop, started["id"].as_str().unwrap(), NOW, 1_000)];
    let body = json!({"server": "srv_9", "minutes": minutes});
    let (status, kept) = call(&app, Method::POST, "/v1/agent/metrics", Some(body), Some(&outsider)).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(0)));
    let (_, view) =
        call(&app, Method::GET, "/v1/projects/shop/metrics?minutes=1440", None, Some(TOKEN)).await;
    assert_eq!(view["minutes"], json!([]));
    let mine = key_for(&state, "team_default", "srv_1");
    let as_another = json!({"server": "srv_2", "minutes": []});
    let (status, _) = call(&app, Method::POST, "/v1/agent/metrics", Some(as_another), Some(&mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a server's key sends as its own server alone");
}
