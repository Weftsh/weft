//! An agent a release or more behind the control plane: a build that asks what it does not know fails, saying so.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::tests::{agent, authed, project_with_builds};

/// shop with `setting` made on it, and a deploy of it waiting.
async fn deploying(setting: Value) -> Router {
    let (app, _) = project_with_builds(&[]).await;
    let (status, shop) = authed(&app, Method::PUT, "/v1/projects/shop", Some(setting)).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    app
}

async fn deployed(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/projects/shop/deployments", None).await.1[0].clone()
}

/// Agents before 0.1.2 read past the project's Dockerfile path: one built the repository without it, found nothing to
/// build, served the source as files and reported the deploy ready.
#[tokio::test]
async fn a_deploy_with_a_dockerfile_path_fails_on_an_agent_that_would_leave_it_out() {
    let app = deploying(json!({"dockerfile_path": "ci_cd/Dockerfile"})).await;
    let hook =
        json!({"url": "https://hooks.example.com/weft", "events": ["deploy.started", "deploy.failed"]});
    let (_, hook) = authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    let (status, claimed) =
        agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.1.1"})).await;
    assert_eq!((status, claimed), (StatusCode::OK, json!({})), "it is given nothing to build");
    let deploy = deployed(&app).await;
    assert_eq!((deploy["status"].as_str(), deploy["production"].as_bool()), (Some("failed"), Some(false)));
    let why = deploy["error"].as_str().unwrap();
    assert!(
        why.starts_with("srv_1's agent is 0.1.1, and the project's Dockerfile path needs 0.1.2"),
        "{why}"
    );
    let told = format!("/v1/hooks/{}/deliveries", hook["id"].as_str().unwrap());
    let (_, told) = authed(&app, Method::GET, &told, None).await;
    let events: Vec<_> = told.as_array().unwrap().iter().map(|delivery| &delivery["event"]).collect();
    assert_eq!(events, ["deploy.failed"], "it never started");
}

#[tokio::test]
async fn an_agent_that_knows_what_a_deploy_asks_or_is_asked_nothing_new_builds_it() {
    let path = json!({"dockerfile_path": "ci_cd/Dockerfile"});
    for (setting, version) in [
        (path.clone(), json!("0.1.2")),
        (path.clone(), json!("0.1.10")),
        // One built from source, or that says no release, is not taken for an old one.
        (path.clone(), json!("0.0.0")),
        (path, Value::Null),
        (json!({"build_command": "make"}), json!("0.1.0")),
    ] {
        let app = deploying(setting.clone()).await;
        let hello = json!({"server": "srv_1", "version": version});
        let (_, claimed) = agent(&app, "/v1/agent/claim", hello).await;
        assert_eq!(claimed["job"]["work"]["build"], setting, "{version}");
    }
}
