//! Each project's production branch, as `projects.create` and `projects.update` set it (decision 0065).

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{EnvTarget, Placement, RevisionId, TeamId, Timestamp};
use weft_ports::ServerStore;

use super::tests::{AGENT_TOKEN, State, app, authed, call, state};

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
        .finish(&project.id, &id, weft_domain::BuildEnd::Ready, Vec::new(), None, None)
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
        .finish(&project.id, &before, weft_domain::BuildEnd::Ready, Vec::new(), None, None)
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

/// A build of the production branch is production's process at its preview name too (decision 0051): that name
/// is routed where production runs, wherever previews are placed.
#[tokio::test]
async fn routes_the_production_branchs_preview_name_where_production_runs() {
    let state = state();
    let app = super::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    built(&app, &state, "main").await;
    built(&app, &state, "feature/login").await;
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    for (environment, server) in [(EnvTarget::Production, "srv_1"), (EnvTarget::Preview, "srv_2")] {
        let server = weft_domain::ServerId::parse(server).unwrap();
        let placement = Placement {
            project: project.id.clone(),
            environment,
            server,
            memory_mb: 512,
            placed_at: Timestamp::from_millis(0),
        };
        state.servers.place(placement).await.unwrap();
    }
    let hosts = |server: &'static str| {
        let app = app.clone();
        async move {
            let path = format!("/v1/agent/routes?server={server}");
            let (_, table) = call(&app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
            let routes = table["routes"].as_array().unwrap().clone();
            routes.iter().map(|r| r["host"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        }
    };
    assert_eq!(hosts("srv_1").await, ["shop-1757ems0.weft.test", "main--shop-1757ems0.preview.test"]);
    assert_eq!(hosts("srv_2").await, ["feature-login--shop-1757ems0.preview.test"]);
}

/// A space left beside a slash would be trimmed as the directory is read back, and make another of it, or none.
#[tokio::test]
async fn refuses_a_root_directory_that_would_not_read_back_and_keeps_one_with_spaces_and_a_slash_after_it() {
    let app = app();
    for root in [".. /", "../", " .. /", "web/.. /"] {
        let shop = json!({"name": "shop", "repo": "acme/shop", "root_directory": root});
        let (status, refused) = authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{root:?}: {refused}");
        assert!(refused["message"].as_str().is_some_and(|why| why.contains("root")), "{refused}");
    }
    let shop = json!({"name": "shop", "repo": "acme/shop", "root_directory": " apps/web / "});
    let (status, created) = authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
    assert_eq!((status, &created["root_directory"]), (StatusCode::CREATED, &json!("apps/web")), "{created}");
}
