use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{
    ManualClock, MemoryAccounts, MemoryActivity, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv,
    MemoryJobs, MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_contracts::{AGENT_ROUTES, OPERATIONS, Operation, WEBHOOK_ROUTES};

use super::*;
use crate::config::Config;
use crate::state::InMemory;

pub(crate) const TOKEN: &str = "test-token-test-token-test-token-0";
pub(super) const AGENT_TOKEN: &str = "agent-token-agent-token-agent-token";

pub(super) type State = AppState<InMemory>;

pub(crate) fn state() -> State {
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
        mcp_url: None,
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
        private_ssh: false,
        stripe: None,
        web_risk: None,
        preview_wildcard: true,
        abuse: Default::default(),
        github_urls: crate::config::GitHubUrls::github_com(),
    };
    let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
    let (activity, deployments) = (MemoryActivity::default(), MemoryDeployments::beside(&projects));
    let servers = MemoryServers::beside(&activity);
    let marketplace = weft_adapter_fakes::MemoryMarketplace::beside(&projects, &env, &activity, &servers);
    let stores = (
        projects,
        deployments,
        MemoryJobs::default(),
        servers,
        env,
        MemoryLogs::default(),
        MemoryDomains::default(),
        MemoryBypass::default(),
        MemoryAccounts::default(),
        weft_adapter_fakes::MemoryClouds::default(),
        activity,
        weft_adapter_fakes::MemoryIdempotency::default(),
        weft_adapter_fakes::MemoryStorage::default(),
        weft_adapter_fakes::MemoryMetrics::default(),
        weft_adapter_fakes::MemoryUptime::default(),
        weft_adapter_fakes::MemoryBackgroundJobs::default(),
        weft_adapter_fakes::MemoryRollouts::default(),
        weft_adapter_fakes::MemoryDiskWrites::default(),
        weft_adapter_fakes::MemoryBilling::default(),
        weft_adapter_fakes::MemoryAllowances::default(),
        weft_adapter_fakes::MemoryAbuse::default(),
        weft_adapter_fakes::MemoryUploads::default(),
        weft_adapter_fakes::MemoryAppStates::default(),
        weft_adapter_fakes::MemoryNetworks::default(),
        marketplace,
        weft_adapter_fakes::MemoryShareLinks::default(),
        weft_adapter_fakes::MemoryAppKeys::default(),
        weft_adapter_fakes::MemoryReferrals::default(),
        weft_adapter_fakes::MemoryHygiene::default(),
        weft_adapter_fakes::MemoryWebhooks::default(),
    );
    AppState::new(stores, SequentialIds::default(), ManualClock::at(1_000), TestSealer::default(), &config)
}

pub(super) fn app() -> Router {
    router(state())
}

pub(super) async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method.clone()).uri(path);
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
    let answer = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    held_to_the_document(&method, path, status, &answer);
    (status, answer)
}

static DOCUMENT: std::sync::LazyLock<Value> = std::sync::LazyLock::new(weft_contracts::openapi::document);

/// Every answer an operation gives a test is what the OpenAPI document says it answers (decision 0110): its schema for
/// the status, every field named and of its type, or an `ApiError` for a refusal.
pub(super) fn held_to_the_document(method: &Method, path: &str, status: StatusCode, answer: &Value) {
    let Some(op) = weft_contracts::operations::operation_for(method.as_str(), path) else { return };
    if let Err(why) = weft_contracts::openapi::answer_fits(&DOCUMENT, op.id, status.as_u16(), answer) {
        panic!(
            "{method} {path} ({}) answered {status} with what docs/openapi.json does not say: {why}\n{answer}",
            op.id
        );
    }
}

pub(crate) async fn authed(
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
    let shop = json!({"id": "prj_1", "name": "shop", "repo": "acme/shop", "created_at": 1000,
        "production_branch": "main", "url": "https://shop-1757ems0.weft.test",
        "freeze": super::freeze_tests::left_to_weft(),
        "memory": weft_contracts::MemoryView::of(&weft_domain::MemoryFigures::default()),
        "branch_previews_enabled": true, "auto_deploy": true});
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

pub(crate) fn method(op: &Operation) -> Method {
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

pub(crate) fn path(op: &Operation) -> String {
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
        let outcome = if *ok {
            weft_domain::BuildEnd::Ready
        } else {
            weft_domain::BuildEnd::Failed("`npm run build` exited with 1".to_owned())
        };
        state.deployments().finish(&project.id, &id, outcome, Vec::new(), None, None).await.unwrap();
        ids.push(id.to_string());
    }
    (app, ids)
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

/// An agent says a skip with `succeeded` false beside it, for control planes before skipping (decision 0068).
#[tokio::test]
async fn keeps_a_build_its_agent_says_was_skipped_skipped_and_never_live() {
    let (app, _) = project_with_builds(&[]).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(claimed["job"]["work"].get("pushed"), None, "a deploy someone asked for was not pushed");
    let id = claimed["job"]["id"].as_str().unwrap();
    let why = "`true` exited 0: vercel.json's ignoreCommand skips this deploy";
    let report = json!({"server": "srv_1", "succeeded": false, "detail": why, "skipped": why});
    let (status, _) = agent(&app, &format!("/v1/agent/jobs/{id}/report"), report).await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let said = (list[0]["status"].as_str(), list[0]["skipped"].as_str(), list[0].get("error"));
    assert_eq!(said, (Some("skipped"), Some(why), None));
    assert_eq!(list[0]["production"].as_bool(), Some(false));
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
            {"host": "shop-1757ems0.weft.test", "project": "prj_1", "revision": ids[0], "environment": "production"},
            {"host": "feature-login--shop-1757ems0.preview.test", "project": "prj_1", "revision": ids[1], "environment": "preview",
             "freeze_after_seconds": 900},
            {"host": "main--shop-1757ems0.preview.test", "project": "prj_1", "revision": ids[0], "environment": "preview", "runs_as_production": true}
        ])
    );
}

#[tokio::test]
async fn lists_the_servers_whose_agents_called() {
    let app = app();
    let hello = json!({"server": "srv_1", "version": "0.3.0", "memory_mb": 3936, "router_version": "0.2.9"});
    agent(&app, "/v1/agent/claim", hello).await;
    let (status, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        servers,
        json!([{"id": "srv_1", "agent_version": "0.3.0", "router_version": "0.2.9", "status": "online", "first_seen": 1000, "last_seen": 1000,
            "memory_mb": 3936, "reserved_mb": 0, "labels": ["build", "preview", "prod"],
            "room": {"productions": 7, "previews": 15, "free_mb": 3936, "takes_memory": false}}])
    );
}

#[tokio::test]
async fn an_offline_server_offers_no_room_since_nothing_is_placed_on_it() {
    let clock = std::sync::Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = super::router(state);
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.3.0", "memory_mb": 3936})).await;
    clock.advance(std::time::Duration::from_secs(60));
    let (_, servers) = authed(&app, Method::GET, "/v1/servers", None).await;
    assert_eq!((servers[0]["status"].as_str(), servers[0].get("room")), (Some("offline"), None), "{servers}");
}

#[tokio::test]
async fn serves_the_openapi_document_to_anyone() {
    let app = app();
    let (status, document) =
        call(&app, Method::GET, weft_contracts::openapi::OPENAPI_ROUTE, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document, weft_contracts::openapi::document(), "the document docs/openapi.json holds");
    assert_eq!(document["paths"]["/v1/projects"]["post"]["operationId"], "projects.create");
}
