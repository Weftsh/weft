//! Each project's production branch, as `projects.create` and `projects.update` set it (decision 0065).

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{RevisionId, TeamId};

use super::tests::{State, app, authed, state};

async fn plan(app: &Router, branch: Option<&str>) -> (Value, Value) {
    let body = json!({"branch": branch, "dry_run": true});
    let (status, plan) = authed(app, Method::POST, "/v1/projects/shop/deployments", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    (plan["branch"].clone(), plan["environment"].clone())
}

/// Deploys `branch` of shop and has its build succeed: the deployment's id.
async fn built(app: &Router, state: &State, branch: &str) -> String {
    let body = json!({"branch": branch});
    let (status, started) = authed(app, Method::POST, "/v1/projects/shop/deployments", Some(body)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let id = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
    state
        .deployments()
        .finish(&project.id, &id, weft_domain::BuildEnd::Ready, Vec::new(), None)
        .await
        .unwrap();
    id.to_string()
}

async fn production(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/projects/shop", None).await.1["production"]["id"].clone()
}

#[tokio::test]
async fn deploys_the_branch_a_project_names_to_production_and_main_as_a_preview() {
    let app = app();
    let shop = json!({"name": "shop", "repo": "acme/shop", "production_branch": " master "});
    let (status, created) = authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
    assert_eq!((status, &created["production_branch"]), (StatusCode::CREATED, &json!("master")));
    assert_eq!(plan(&app, None).await, (json!("master"), json!("production")));
    assert_eq!(plan(&app, Some("main")).await, (json!("main"), json!("preview")));
}

#[tokio::test]
async fn a_new_production_branch_applies_from_the_next_deploy() {
    let state = state();
    let app = super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let main = built(&app, &state, "main").await;
    let body = json!({"branch": "release"});
    let (_, before) = authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(body)).await;
    let change = json!({"production_branch": "release"});
    let (status, shop) = authed(&app, Method::PUT, "/v1/projects/shop", Some(change)).await;
    assert_eq!((status, &shop["production_branch"]), (StatusCode::OK, &json!("release")), "{shop}");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let before = RevisionId::parse(before["id"].as_str().unwrap()).unwrap();
    state
        .deployments()
        .finish(&project.id, &before, weft_domain::BuildEnd::Ready, Vec::new(), None)
        .await
        .unwrap();
    assert_eq!(production(&app).await, json!(main), "made as a preview, it stays one");
    assert_eq!(plan(&app, None).await, (json!("release"), json!("production")));
    let release = built(&app, &state, "release").await;
    assert_eq!(production(&app).await, json!(release));
    built(&app, &state, "main").await;
    assert_eq!(production(&app).await, json!(release), "main is a preview now");
}

#[tokio::test]
async fn refuses_a_production_branch_git_could_take_for_an_option_and_moves_nothing() {
    let app = app();
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    for branch in ["--upload-pack=touch /tmp/weft-pwned", "", "a..b"] {
        let change = json!({"root_directory": "web", "production_branch": branch});
        let (status, refused) = authed(&app, Method::PUT, "/v1/projects/shop", Some(change)).await;
        assert_eq!(
            (status, refused["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_input")),
            "{branch:?}: {refused}"
        );
    }
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!((&shop["root_directory"], &shop["production_branch"]), (&Value::Null, &json!("main")));
    let made = json!({"name": "blog", "repo": "acme/blog", "production_branch": "-x"});
    let (status, refused) = authed(&app, Method::POST, "/v1/projects", Some(made)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("is not a branch name git allows"), "{refused}");
}
