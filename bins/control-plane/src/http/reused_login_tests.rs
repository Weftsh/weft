//! A GitHub login is not a person: GitHub lets anyone take one that was given up. These sign in as another account
//! under a member's login, and as a member under a login of their own that has changed (decision
//! 0219).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use weft_adapter_fakes::FakeGitHub;
use weft_domain::TeamId;

use super::asked_at_github::tests::confirmed_at_github;
use super::oauth::tests::send as ask;
use super::sign_in_tests::{get, send, state};
use crate::state::{AppState, InMemory};

const HERE: &str = "https://cp.weft.test";

/// A control plane with GitHub sign-in, and its GitHub.
pub(super) fn signing_in(open_sign_up: bool) -> (AppState<InMemory>, Arc<FakeGitHub>) {
    let github = Arc::new(FakeGitHub::default());
    let mut state = state().with_github(Arc::clone(&github));
    state.open_sign_up = open_sign_up;
    (state, github)
}

/// Goes through GitHub as account `id`, which goes by `login` now: the session cookie, and where the browser lands.
pub(super) async fn signs_in(
    state: &AppState<InMemory>,
    github: &FakeGitHub,
    account: (u64, &str),
) -> (String, String) {
    signs_in_from(state, github, account, "/v1/auth/github").await
}

/// The same, by the link `start`.
pub(super) async fn signs_in_from(
    state: &AppState<InMemory>,
    github: &FakeGitHub,
    (id, login): (u64, &str),
    start: &str,
) -> (String, String) {
    let code = github.sign_in_as(id, login, &[], &[]).unwrap();
    signs_in_with(state, &code, start).await
}

/// The same, as whoever GitHub gave `code` for.
pub(super) async fn signs_in_with(state: &AppState<InMemory>, code: &str, start: &str) -> (String, String) {
    let (_, location, cookies, _) = send(state, get(start)).await;
    let nonce = location.unwrap().split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    let kept = cookies.first().unwrap().split(';').next().unwrap();
    let back = format!("/v1/auth/github/callback?code={code}&state={nonce}");
    let (_, location, cookies, _) = send(state, with_cookie(get(&back), kept)).await;
    let session = cookies.iter().find(|c| c.starts_with("__Host-weft_session=")).unwrap();
    (session.split(';').next().unwrap().to_owned(), location.unwrap_or_default())
}

pub(super) fn with_cookie(mut request: Request<Body>, cookie: &str) -> Request<Body> {
    request.headers_mut().insert(header::COOKIE, cookie.parse().unwrap());
    request
}

/// A form a page sends, from `origin`.
pub(super) fn form(path: &str, cookie: &str, origin: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(path)
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, origin)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

/// What the API answers `cookie`'s browser at `path`.
pub(super) async fn api(state: &AppState<InMemory>, cookie: &str, path: &str) -> (StatusCode, String) {
    let (status, _, _, body) = send(state, with_cookie(get(path), cookie)).await;
    (status, body)
}

/// The token `weft login` is handed for this browser, once GitHub names `account`.
async fn cli_token(
    state: &AppState<InMemory>,
    github: &FakeGitHub,
    cookie: &str,
    account: (u64, &str),
) -> String {
    let fields = "port=50123&state=abcdef0123456789abcd";
    let app = crate::http::router(state.clone());
    let from_here = [("cookie", cookie), ("origin", HERE)];
    let sent = ask(&app, axum::http::Method::POST, "/v1/auth/cli", &from_here, fields).await;
    let location = match sent.status {
        StatusCode::SEE_OTHER => sent.location(),
        _ => confirmed_at_github(&app, github, cookie, &sent, account).await,
    };
    location.split("&token=").nth(1).unwrap_or_default().split('&').next().unwrap().to_owned()
}

async fn with_token(state: &AppState<InMemory>, token: &str, path: &str) -> StatusCode {
    let mut request = get(path);
    request.headers_mut().insert(header::AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
    send(state, request).await.0
}

async fn create_project(state: &AppState<InMemory>, token: &str, body: &str) -> StatusCode {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/projects")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    send(state, request).await.0
}

#[tokio::test]
async fn another_account_that_takes_a_members_login_is_not_the_member() {
    let (state, github) = signing_in(false);
    state.accounts().add_member(&TeamId::first(), "alice").await.unwrap();
    let (alice, _) = signs_in(&state, &github, (7, "alice")).await;
    assert_eq!(api(&state, &alice, "/v1/projects").await.0, StatusCode::OK);
    // Alice renames her account, and somebody else takes the login GitHub freed.
    let (taker, _) = signs_in(&state, &github, (9, "alice")).await;
    let (status, why) = api(&state, &taker, "/v1/projects").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{why}");
    assert_eq!(
        cli_token(&state, &github, &taker, (9, "alice")).await,
        "",
        "nor does `weft login` get a token"
    );
    assert_eq!(api(&state, &alice, "/v1/projects").await.0, StatusCode::OK, "alice's own session goes on");
}

#[tokio::test]
async fn a_member_whose_login_changed_keeps_their_team_and_their_tokens() {
    let (state, github) = signing_in(true);
    let (alice, _) = signs_in(&state, &github, (7, "alice")).await;
    assert_eq!(api(&state, &alice, "/v1/projects").await.0, StatusCode::OK);
    let token = cli_token(&state, &github, &alice, (7, "alice")).await;
    let project = r#"{"name":"shop","repo":"acme/shop"}"#;
    assert_eq!(create_project(&state, &token, project).await, StatusCode::CREATED);
    let (renamed, _) = signs_in(&state, &github, (7, "alice-dev")).await;
    assert!(api(&state, &renamed, "/v1/projects").await.1.contains("shop"), "her team, and what is in it");
    let (_, members) = api(&state, &renamed, "/v1/members").await;
    assert!(members.contains("\"alice-dev\"") && !members.contains("\"alice\""), "{members}");
    assert_eq!(
        with_token(&state, &token, "/v1/projects").await,
        StatusCode::OK,
        "her token still acts for her"
    );
    let (taker, _) = signs_in(&state, &github, (9, "alice")).await;
    let (status, members) = api(&state, &taker, "/v1/members").await;
    assert_eq!(status, StatusCode::OK, "open to sign-up, the account that took the login gets a team");
    assert!(!members.contains("alice-dev"), "and it is not hers: {members}");
    assert!(!api(&state, &taker, "/v1/projects").await.1.contains("shop"), "nor is anything in it");
}
