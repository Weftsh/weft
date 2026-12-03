//! GitHub's webhook, attacked and used: only a delivery signed with the secret deploys anything.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{
    ManualClock, MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs,
    MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestMessageAuth, TestSealer,
};
use weft_application::NewProject;
use weft_ports::MessageAuth;

use crate::config::Config;
use crate::http::router;
use crate::state::{AppState, InMemory};

const SECRET: &str = "the webhook secret";

async fn state() -> AppState<InMemory> {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        platform_domain: "weft.test".to_owned(),
        previews_domain: "preview.test".to_owned(),
        token: "t".repeat(32),
        agent_token: None,
        database_url: None,
        secret_key: None,
        github_webhook_secret: Some(SECRET.to_owned()),
        public_url: "http://cp.weft.test".to_owned(),
        github_app: None,
        releases_url: "https://releases.weft.test".to_owned(),
        release_version: "0.1.0".to_owned(),
        freeze_previews_after: Some(900),
        posthog: None,
        github_token: None,
        dashboard_dir: None,
        cloud_apis: crate::config::CloudApis::default(),
        vercel_api: None,
        open_sign_up: false,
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
    );
    let state =
        AppState::new(stores, SequentialIds::default(), ManualClock::at(1), TestSealer::default(), &config)
            .with_github_webhook(TestMessageAuth::new(SECRET));
    let shop = NewProject { name: "shop".to_owned(), repo: "acme/shop".to_owned(), root_directory: None };
    state.projects().create(&weft_domain::TeamId::first(), &shop).await.unwrap();
    state
}

/// A commit as GitHub sends it: its full id.
const COMMIT: &str = "1a2b3c0000000000000000000000000000000000";

fn push(reference: &str, after: &str) -> String {
    json!({ "ref": reference, "after": after, "deleted": false, "repository": { "full_name": "acme/shop" } })
        .to_string()
}

fn signature(secret: &str, body: &str) -> String {
    let tag = TestMessageAuth::new(secret).sign(body.as_bytes());
    format!("sha256={}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

async fn deliver(
    state: &AppState<InMemory>,
    event: &str,
    body: &str,
    signature: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::post("/v1/webhooks/github").header("x-github-event", event);
    if let Some(signature) = signature {
        request = request.header("x-hub-signature-256", signature);
    }
    let response =
        router(state.clone()).oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn deployments(state: &AppState<InMemory>) -> usize {
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    state.deployments().list(&project.id).await.unwrap().revisions.len()
}

#[tokio::test]
async fn deploys_the_pushed_branch_at_its_commit() {
    let state = state().await;
    let body = push("refs/heads/feature/login", COMMIT);
    let (status, answer) = deliver(&state, "push", &body, Some(&signature(SECRET, &body))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(answer["deployments"][0]["project"], "shop");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let revision = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    assert_eq!((revision.branch.as_str(), revision.commit.as_deref()), ("feature/login", Some(COMMIT)));
}

#[tokio::test]
async fn refuses_an_unsigned_a_forged_or_a_tampered_delivery() {
    let state = state().await;
    let body = push("refs/heads/main", COMMIT);
    let tampered = push("refs/heads/main", "e7110000000000000000000000000000000000ff");
    for (body, signature) in [
        (body.clone(), None),
        (body.clone(), Some(signature("another secret", &body))),
        (body.clone(), Some("sha256=zz".to_owned())),
        (body.clone(), Some(signature(SECRET, &body).replace("sha256=", "sha1="))),
        // A signature GitHub really made, over a body someone changed.
        (tampered, Some(signature(SECRET, &body))),
    ] {
        let (status, answer) = deliver(&state, "push", &body, signature.as_deref()).await;
        assert_eq!(
            (status, answer["code"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("unauthorized")),
            "{signature:?}"
        );
    }
    assert_eq!(deployments(&state).await, 0);
}

#[tokio::test]
async fn answers_pings_and_ignores_other_events() {
    let state = state().await;
    let (status, answer) = deliver(&state, "ping", "{}", Some(&signature(SECRET, "{}"))).await;
    assert_eq!((status, answer["pong"].as_bool()), (StatusCode::OK, Some(true)));
    let (status, _) = deliver(&state, "issues", "{}", Some(&signature(SECRET, "{}"))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(deployments(&state).await, 0);
}

#[tokio::test]
async fn is_off_without_a_secret() {
    let mut state = state().await;
    state.github_webhook = None;
    let body = push("refs/heads/main", COMMIT);
    let (status, answer) = deliver(&state, "push", &body, Some(&signature(SECRET, &body))).await;
    assert_eq!((status, answer["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
}
