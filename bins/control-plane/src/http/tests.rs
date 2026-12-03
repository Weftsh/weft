use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{
    ManualClock, MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs,
    MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_contracts::{AGENT_ROUTES, OPERATIONS, Operation, WEBHOOK_ROUTES};

use super::*;
use crate::config::Config;
use crate::state::InMemory;

pub(super) const TOKEN: &str = "test-token-test-token-test-token-0";
pub(super) const AGENT_TOKEN: &str = "agent-token-agent-token-agent-token";

type State = AppState<InMemory>;

pub(super) fn state() -> State {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        platform_domain: "weft.test".to_owned(),
        previews_domain: "preview.test".to_owned(),
        token: TOKEN.to_owned(),
        agent_token: Some(AGENT_TOKEN.to_owned()),
        database_url: None,
        secret_key: None,
        github_webhook_secret: None,
        public_url: "http://cp.weft.test".to_owned(),
        github_app: None,
        weft_app: None,
        releases_url: "https://releases.weft.test".to_owned(),
        release_version: "0.1.0".to_owned(),
        freeze_previews_after: Some(900),
        posthog: None,
        github_token: None,
        dashboard_dir: None,
        cloud_apis: crate::config::CloudApis::default(),
        vercel_api: None,
        open_sign_up: false,
        private_buckets: false,
        github_urls: crate::config::GitHubUrls::github_com(),
    };
    let stores = (
        MemoryProjects::default(),
        MemoryDeployments::default(),
        MemoryJobs::default(),
        MemoryServers::default(),
        MemoryEnv::default(),
        MemoryLogs::default(),
        MemoryDomains::default(),
        MemoryBypass::default(),
        MemoryAccounts::default(),
        weft_adapter_fakes::MemoryClouds::default(),
        weft_adapter_fakes::MemoryActivity::default(),
        weft_adapter_fakes::MemoryIdempotency::default(),
        weft_adapter_fakes::MemoryStorage::default(),
    );
    AppState::new(stores, SequentialIds::default(), ManualClock::at(1_000), TestSealer::default(), &config)
}

fn app() -> Router {
    router(state())
}

pub(super) async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(json) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

pub(super) async fn authed(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call(app, method, path, body, Some(TOKEN)).await
}

#[tokio::test]
async fn creates_a_project_and_serves_it_back() {
    let app = app();
    let (status, created) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "Acme/Shop"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    let mut shop = json!({"id": "prj_1", "name": "shop", "repo": "acme/shop", "created_at": 1000});
    shop["url"] = json!("https://shop.weft.test");
    shop["freeze"] = json!({"previews": "default", "production": "default", "previews_after_minutes": 15});
    assert_eq!(created, shop);
    assert_eq!(authed(&app, Method::GET, "/v1/projects/shop", None).await, (StatusCode::OK, created.clone()));
    assert_eq!(authed(&app, Method::GET, "/v1/projects", None).await, (StatusCode::OK, json!([created])));
}

#[tokio::test]
async fn answers_mistakes_with_a_code_and_a_message() {
    let app = app();
    let (status, body) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "My Shop", "repo": "a/b"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_input");

    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "a/b"}))).await;
    let (status, body) =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "a/c"}))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));

    let (status, body) = authed(&app, Method::GET, "/v1/projects/nope", None).await;
    assert_eq!((status, body["message"].as_str()), (StatusCode::NOT_FOUND, Some("no project called nope")));

    let (status, body) = authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop"}))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")));
}

#[tokio::test]
async fn refuses_every_operation_without_the_token() {
    let app = app();
    for op in OPERATIONS {
        for token in [None, Some("wrong-token")] {
            let (status, body) = call(&app, method(op), &path(op), Some(json!({})), token).await;
            assert_eq!(
                (status, body["code"].as_str()),
                (StatusCode::UNAUTHORIZED, Some("unauthorized")),
                "{}",
                op.id
            );
        }
    }
    assert_eq!(call(&app, Method::GET, "/healthz", None, None).await.0, StatusCode::OK);
}

/// API parity: every operation in the contract is routed here. A route that does not exist answers with
/// axum's empty 404 or a 405; a routed one answers with JSON.
#[tokio::test]
async fn serves_every_operation_in_the_contract() {
    let app = app();
    for op in OPERATIONS {
        let (status, body) = authed(&app, method(op), &path(op), Some(json!({}))).await;
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{} is not routed", op.id);
        assert!(!body.is_null(), "{} answered {status} without a JSON body: not routed", op.id);
    }
}

fn method(op: &Operation) -> Method {
    http_method(op.method)
}

fn http_method(method: weft_contracts::Method) -> Method {
    match method {
        weft_contracts::Method::Get => Method::GET,
        weft_contracts::Method::Post => Method::POST,
        weft_contracts::Method::Put => Method::PUT,
        weft_contracts::Method::Delete => Method::DELETE,
    }
}

fn path(op: &Operation) -> String {
    op.path.replace("{name}", "parity-probe").replace("{id}", "rev_probe")
}

#[test]
fn compares_tokens_without_short_circuiting_on_length_alone() {
    assert!(same(b"abc", b"abc"));
    assert!(!same(b"abc", b"abd"));
    assert!(!same(b"abc", b"abcd"));
}

/// A project with one finished build per entry: (branch, succeeded). Returns the app and the revision ids.
pub(super) async fn project_with_builds(builds: &[(&str, bool)]) -> (Router, Vec<String>) {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let mut ids = Vec::new();
    for (branch, ok) in builds {
        let (_, started) =
            authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(json!({"branch": branch})))
                .await;
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let outcome = if *ok { Ok(()) } else { Err("`npm run build` exited with 1".to_owned()) };
        state
            .deployments()
            .finish(&project.id, &id, outcome, Vec::new(), crate::state::PRODUCTION_BRANCH, None)
            .await
            .unwrap();
        ids.push(id.to_string());
    }
    (app, ids)
}

#[tokio::test]
async fn starts_a_deploy_that_builds_before_it_serves() {
    let (app, _) = project_with_builds(&[]).await;
    let (status, body) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        body,
        json!({"id": "rev_2", "branch": "main", "status": "building", "production": false,
               "url": "https://main--shop.preview.test", "created_at": 1000})
    );
}

#[tokio::test]
async fn lists_deployments_and_marks_the_one_production_serves() {
    let (app, ids) = project_with_builds(&[("main", true), ("feature/login", true)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(list[0]["url"], "https://feature-login--shop.preview.test");
    assert_eq!((list[0]["production"].as_bool(), list[1]["production"].as_bool()), (Some(false), Some(true)));
    assert_eq!(list[1]["id"], ids[0].as_str());
    assert_eq!(list[1]["url"], "https://shop.weft.test");
}

#[tokio::test]
async fn lists_projects_with_what_production_serves_and_the_build_after_it() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", false)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert_eq!(list[0]["production"]["id"], ids[0].as_str());
    assert_eq!(list[0]["production"]["url"], "https://shop.weft.test");
    assert_eq!(
        (list[0]["newest"]["id"].as_str(), list[0]["newest"]["status"].as_str()),
        (Some(ids[1].as_str()), Some("failed"))
    );
    let (_, one) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(one["production"], list[0]["production"]);
    assert_eq!(one["newest"], list[0]["newest"]);
}

#[tokio::test]
async fn says_nothing_of_a_newest_build_when_production_serves_it() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert!(list[0]["production"].is_object());
    assert!(list[0].get("newest").is_none(), "{list}");
    let (app, _) = project_with_builds(&[]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert!(list[0].get("production").is_none() && list[0].get("newest").is_none(), "{list}");
}

#[tokio::test]
async fn says_why_a_build_waits_when_no_server_can_take_it() {
    let (app, _) = project_with_builds(&[]).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let why = list[0]["waits"].as_str().unwrap_or_default();
    assert!(why.starts_with("no server has the label `prod`"), "{list}");
    let (_, projects) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert_eq!(projects[0]["newest"]["waits"], list[0]["waits"]);
}

#[tokio::test]
async fn promotes_and_rolls_back_without_rebuilding() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", true)]).await;
    let (status, live) = authed(&app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert_eq!((status, live["id"].as_str()), (StatusCode::OK, Some(ids[0].as_str())));
    let promote = format!("/v1/projects/shop/deployments/{}/promote", ids[1]);
    let (status, live) = authed(&app, Method::POST, &promote, None).await;
    assert_eq!(
        (status, live["id"].as_str(), live["production"].as_bool()),
        (StatusCode::OK, Some(ids[1].as_str()), Some(true))
    );
}

#[tokio::test]
async fn explains_what_cannot_be_promoted_or_rolled_back() {
    let (app, ids) = project_with_builds(&[("main", false)]).await;
    let promote = format!("/v1/projects/shop/deployments/{}/promote", ids[0]);
    let (status, body) = authed(&app, Method::POST, &promote, None).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
    let (status, _) = authed(&app, Method::POST, "/v1/projects/shop/deployments/rev_404/promote", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = authed(&app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert_eq!(
        (status, body["message"].as_str()),
        (StatusCode::CONFLICT, Some("there is no earlier revision to roll back to"))
    );
}

pub(super) async fn agent(app: &Router, path: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, path, Some(body), Some(AGENT_TOKEN)).await
}

#[tokio::test]
async fn hands_a_deploy_to_an_agent_and_puts_it_live_on_its_report() {
    let (app, _) = project_with_builds(&[]).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (status, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(status, StatusCode::OK);
    let job = claimed["job"].clone();
    assert_eq!(job["work"]["kind"], "build");
    assert_eq!(job["work"]["revision"], started["id"]);
    assert_eq!(job["work"]["repo"], "acme/shop");
    assert_eq!(job["lease_seconds"], 30);
    let id = job["id"].as_str().unwrap();
    let (status, _) = agent(&app, &format!("/v1/agent/jobs/{id}/renew"), json!({"server": "srv_1"})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) =
        agent(&app, &format!("/v1/agent/jobs/{id}/report"), json!({"server": "srv_1", "succeeded": true}))
            .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!((list[0]["status"].as_str(), list[0]["production"].as_bool()), (Some("ready"), Some(true)));
}

#[tokio::test]
async fn tells_an_agent_when_there_is_nothing_to_do_and_refuses_a_stranger() {
    let (app, _) = project_with_builds(&[]).await;
    let (status, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!((status, claimed), (StatusCode::OK, json!({})));
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let id = claimed["job"]["id"].as_str().unwrap().to_owned();
    let (status, body) =
        agent(&app, &format!("/v1/agent/jobs/{id}/report"), json!({"server": "srv_2", "succeeded": true}))
            .await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
}

#[tokio::test]
async fn keeps_user_and_agent_tokens_apart() {
    let app = app();
    let (status, _) =
        call(&app, Method::POST, "/v1/agent/claim", Some(json!({"server": "srv_1"})), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a user token is not an agent token");
    let (status, _) = call(&app, Method::GET, "/v1/projects", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "an agent token is not a user token");
}

/// Every agent route in the contract is served.
/// Webhook routes answer with JSON even when they are off (a 404 saying how to turn them on).
#[tokio::test]
async fn serves_every_webhook_route_in_the_contract() {
    let app = app();
    for (method, path) in WEBHOOK_ROUTES {
        let (status, answer) = call(&app, http_method(*method), path, Some(json!({})), None).await;
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
        assert!(!answer.is_null(), "{path} answered {status} without JSON: not routed");
    }
}

#[tokio::test]
async fn serves_every_agent_route_in_the_contract() {
    let app = app();
    for (method, path) in AGENT_ROUTES {
        let path = path.replace("{id}", "job_probe");
        let method = http_method(*method);
        let body = Some(json!({"server": "srv_1", "succeeded": true}));
        let (status, answer) = call(&app, method, &path, body, Some(AGENT_TOKEN)).await;
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
        assert!(!answer.is_null(), "{path} answered {status} without JSON: not routed");
    }
}

#[tokio::test]
async fn tells_routers_which_build_serves_each_host() {
    let (app, ids) = project_with_builds(&[("main", true), ("feature/login", true), ("main", false)]).await;
    let (status, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        table["routes"],
        json!([
            {"host": "shop.weft.test", "project": "prj_1", "revision": ids[0], "environment": "production"},
            {"host": "feature-login--shop.preview.test", "project": "prj_1", "revision": ids[1], "environment": "preview",
             "freeze_after_seconds": 900},
            {"host": "main--shop.preview.test", "project": "prj_1", "revision": ids[0], "environment": "preview"}
        ])
    );
}

#[tokio::test]
async fn lists_the_servers_whose_agents_called() {
    let app = app();
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.3.0", "memory_mb": 3936})).await;
    let (status, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        servers,
        json!([{"id": "srv_1", "agent_version": "0.3.0", "status": "online", "first_seen": 1000, "last_seen": 1000,
            "memory_mb": 3936, "reserved_mb": 0, "labels": ["build", "preview", "prod"]}])
    );
}
