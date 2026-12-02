//! The sign-in pages, tried the way an attacker would (decision 0013).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::{
    FakeGitHub, ManualClock, MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv,
    MemoryJobs, MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};

use crate::config::Config;
use crate::http::router;
use crate::state::{AppState, InMemory};

fn state() -> AppState<InMemory> {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        platform_domain: "weft.test".to_owned(),
        previews_domain: "preview.test".to_owned(),
        token: "t".repeat(32),
        agent_token: None,
        database_url: None,
        secret_key: None,
        github_webhook_secret: None,
        public_url: "https://cp.weft.test".to_owned(),
        github_app: None,
        releases_url: "https://releases.weft.test".to_owned(),
        release_version: "0.1.0".to_owned(),
        freeze_previews_after: Some(900),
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
    );
    AppState::new(stores, SequentialIds::default(), ManualClock::at(1), TestSealer::default(), &config)
}

async fn send(
    state: &AppState<InMemory>,
    request: Request<Body>,
) -> (StatusCode, Option<String>, Vec<String>, String) {
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let location = response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_owned());
    let cookies = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect();
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, location, cookies, body)
}

fn get(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn says_sign_in_is_off_when_no_github_app_is_set() {
    let (status, _, _, body) = send(&state(), get("/v1/auth/github")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("WEFT_GITHUB_CLIENT_ID"), "{body}");
}

#[tokio::test]
async fn hands_no_token_to_a_post_without_a_session() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let request = Request::builder()
        .method("POST")
        .uri("/v1/auth/cli")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("port=50123&state=abcdef0123456789abcd"))
        .unwrap();
    let (status, location, _, _) = send(&state, request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(location, None, "nothing goes back to the CLI");
}

#[tokio::test]
async fn hands_no_token_for_a_session_cookie_it_never_issued() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let request = Request::builder()
        .method("POST")
        .uri("/v1/auth/cli")
        .header(header::COOKIE, "weft_session=wbt_test_token_000099")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("port=50123&state=abcdef0123456789abcd"))
        .unwrap();
    assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn keeps_its_cookies_secure_http_only_and_same_site() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let (status, location, cookies, _) = send(&state, get("/v1/auth/github?next=/v1/auth/signed-in")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(location.unwrap().starts_with("https://github.test/login/oauth/authorize?"));
    let cookie = &cookies[0];
    for attribute in ["weft_oauth=", "HttpOnly", "SameSite=Lax", "Secure", "Path=/v1/auth"] {
        assert!(cookie.contains(attribute), "{cookie} lacks {attribute}");
    }
}

fn preview_sign_in(host: &str) -> Request<Body> {
    let ask =
        format!("/v1/auth/preview?host={host}&path=/&challenge=sha256:abcdef0123&origin=https://{host}");
    get(&ask)
}

#[tokio::test]
async fn signs_in_only_to_this_teams_own_hosts() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    state
        .projects()
        .create(
            &state.team,
            &weft_application::NewProject {
                name: "shop".to_owned(),
                repo: "acme/shop".to_owned(),
                root_directory: None,
            },
        )
        .await
        .unwrap();
    // A preview of another domain, and one of a project the team does not have.
    for host in ["main--shop.evil.test", "main--blog.preview.test"] {
        assert_eq!(send(&state, preview_sign_in(host)).await.0, StatusCode::NOT_FOUND, "{host}");
    }
    // Production is signed in to only when the project protects it.
    assert_eq!(send(&state, preview_sign_in("shop.weft.test")).await.0, StatusCode::BAD_REQUEST);
    state.projects().change_access(&state.team, "shop", |p| p.protect_production = true).await.unwrap();
    let (status, location, _, _) = send(&state, preview_sign_in("shop.weft.test")).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "sent to sign in with GitHub");
    assert!(location.unwrap().starts_with("/v1/auth/github?next="));
}
