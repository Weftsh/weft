//! `POST /v1/agent/smoke-tests` and `smoke` on each deployment (decision 0084): a server's word on how a ready
//! preview of its own team's answered, and nobody else's.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::tests::{agent, authed, call, project_with_builds, state};

async fn project_id(app: &axum::Router) -> String {
    let (_, project) = authed(app, Method::GET, "/v1/projects/shop", None).await;
    project["id"].as_str().unwrap().to_owned()
}

fn report(project: &str, revision: &str, status: u16) -> Value {
    json!({
        "server": "srv_1",
        "project": project,
        "revision": revision,
        "smoke": {"status": status, "millis": 312, "screenshot": "0123456789abcdef0123456789abcdef"},
    })
}

async fn smoke_of(app: &axum::Router, revision: &str) -> Value {
    let (_, list) = authed(app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let found = list.as_array().unwrap().iter().find(|d| d["id"] == revision).unwrap();
    found.get("smoke").cloned().unwrap_or(Value::Null)
}

async fn send(app: &axum::Router, body: Value) -> (StatusCode, Value) {
    agent(app, "/v1/agent/smoke-tests", body).await
}

#[tokio::test]
async fn a_ready_preview_keeps_how_it_answered_and_a_later_word_replaces_it() {
    let (app, ids) = project_with_builds(&[("feature/login", true)]).await;
    let shop = project_id(&app).await;
    assert_eq!(smoke_of(&app, &ids[0]).await, Value::Null, "nothing is said before a server says it");
    let (status, kept) = send(&app, report(&shop, &ids[0], 200)).await;
    assert_eq!((status, kept["revision"].as_str()), (StatusCode::OK, Some(ids[0].as_str())), "{kept}");
    let smoke = smoke_of(&app, &ids[0]).await;
    assert_eq!(
        smoke,
        json!({"status": 200, "millis": 312, "screenshot": "0123456789abcdef0123456789abcdef"})
    );
    send(&app, report(&shop, &ids[0], 500)).await;
    assert_eq!(smoke_of(&app, &ids[0]).await["status"], 500);
}

#[tokio::test]
async fn refuses_production_a_failed_build_and_a_deployment_that_is_not_the_teams() {
    let (app, ids) = project_with_builds(&[("main", true), ("broken", false), ("feature/login", true)]).await;
    let shop = project_id(&app).await;
    for refused in [&ids[0], &ids[1]] {
        let (status, why) = send(&app, report(&shop, refused, 200)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{why}");
        assert_eq!(smoke_of(&app, refused).await, Value::Null);
    }
    for (project, revision) in
        [("prj_other", ids[2].as_str()), (shop.as_str(), "rev_nope"), ("../x", "rev_1")]
    {
        let (status, why) = send(&app, report(project, revision, 200)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{project} {revision}: {why}");
    }
    let (status, _) = send(
        &app,
        json!({"server": "srv_1", "project": shop, "revision": ids[2],
        "smoke": {"millis": 1, "screenshot": "../../etc/passwd"}}),
    )
    .await;
    assert!(status.is_client_error(), "a screenshot's name is 32 hex digits: {status}");
    assert_eq!(smoke_of(&app, &ids[2]).await, Value::Null);
}

#[tokio::test]
async fn another_teams_server_says_nothing_of_this_teams_previews_and_a_server_speaks_for_itself_alone() {
    let state = state();
    let app = super::super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let body = json!({"branch": "feature/login"});
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(body)).await;
    let revision = started["id"].as_str().unwrap();
    let shop = project_id(&app).await;
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let outsider = keys.issue(&TeamId::parse("team_other").unwrap(), &ServerId::parse("srv_9").unwrap());
    let theirs = json!({"server": "srv_9", "project": shop, "revision": revision, "smoke": {"status": 200, "millis": 1}});
    let path = "/v1/agent/smoke-tests";
    let (status, _) = call(&app, Method::POST, path, Some(theirs), Some(&outsider)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another team's server is told nothing of this team's projects"
    );
    let mine = keys.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let mut as_another = report(&shop, revision, 200);
    as_another["server"] = json!("srv_2");
    let (status, _) = call(&app, Method::POST, path, Some(as_another), Some(&mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a server's key reports as its own server alone");
    assert_eq!(smoke_of(&app, revision).await, Value::Null);
}
