//! Who is signed in, while the store does not say: every page that asks answers that it could not look, and none that
//! nobody is, which would send somebody signed in through GitHub again.

use axum::http::Method;
use weft_adapter_fakes::AccountRead;

use super::*;
use crate::errors::Said;
use crate::http::oauth::tests::{REDIRECT, asking, browser, register, send};
use crate::http::router;
use crate::http::tests::state;
use tower::ServiceExt;

const HERE: &str = "http://cp.weft.test";
const CLI: &str = "port=50123&state=abcdef0123456789abcdef";

#[tokio::test]
async fn a_session_that_cannot_be_read_is_not_taken_for_nobodys() {
    let state = state().with_github(std::sync::Arc::new(weft_adapter_fakes::FakeGitHub::default()));
    let jar = browser(&state, "octocat", true).await;
    let shop = weft_application::NewProject {
        name: "shop".to_owned(),
        repo: "acme/shop".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    let shop = state.projects().create(&TeamId::first(), &shop).await.unwrap();
    let host = format!("main--shop-{}.preview.test", weft_domain::project_scope(&shop.id));
    let app = router(state.clone());
    let client = asking(&register(&app, "Claude Code", &[REDIRECT]).await, REDIRECT, "s");
    let preview =
        format!("/v1/auth/preview?host={host}&path=/&challenge=sha256:abcdef0123&origin=https://{host}");
    let (to_github, unauthorized) = (StatusCode::SEE_OTHER, StatusCode::UNAUTHORIZED);
    // Each page that asks, and what it answers a browser that is not signed in.
    let pages = [
        (Method::GET, "/v1/auth/join".to_owned(), "", to_github),
        (Method::POST, "/v1/auth/join".to_owned(), "own=yes", unauthorized),
        (Method::POST, "/v1/auth/members".to_owned(), "login=hubot", unauthorized),
        (Method::GET, format!("/oauth/authorize?{client}"), "", to_github),
        (Method::POST, "/oauth/authorize".to_owned(), client.as_str(), unauthorized),
        (Method::GET, format!("/v1/auth/cli?{CLI}"), "", to_github),
        (Method::POST, "/v1/auth/cli".to_owned(), CLI, unauthorized),
        (Method::GET, preview, "", to_github),
        (Method::GET, "/v1/auth/signed-in".to_owned(), "", StatusCode::OK),
    ];
    let ended = "weft_session=wbt_test_token_000099";
    state.accounts.fail_read(AccountRead::Session);
    for (method, path, form, _) in &pages {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, &jar)
            .header(header::ORIGIN, HERE)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(axum::body::Body::from((*form).to_owned()))
            .unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE, "{method} {path}");
        let Some(Said(why)) = answer.extensions().get() else {
            panic!("{method} {path}: no word for the log")
        };
        assert!(why.contains("told to fail Session"), "{method} {path}: {why}");
    }
    // The sign-in itself needs no session to go on.
    let sent = send(&app, Method::GET, "/v1/auth/github", &[("cookie", &jar)], "").await;
    assert!(sent.location().starts_with("https://github.test/login/oauth/authorize?"), "{}", sent.body);

    // A browser with no cookie is not signed in, whether or not the store answers; nor is one whose session ended.
    for (failing, cookie) in [(Some(AccountRead::Session), ""), (None, ""), (None, ended)] {
        state.accounts.fail_read(failing);
        for (method, path, form, answered) in &pages {
            let headers = [("cookie", cookie), ("origin", HERE)];
            let sent = send(&app, method.clone(), path, &headers, form).await;
            assert_eq!(sent.status, *answered, "{method} {path} {cookie:?}: {}", sent.body);
            if *answered == to_github {
                assert!(sent.location().starts_with("/v1/auth/github?next="), "{path}: {}", sent.location());
            }
        }
    }
}

/// The same page says who is on a team: a team that could not be read is not none.
#[tokio::test]
async fn somebody_on_a_team_is_not_told_they_are_on_none_while_it_cannot_be_read() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state.clone());
    let page = async || send(&app, Method::GET, "/v1/auth/signed-in", &[("cookie", &jar)], "").await;
    state.accounts.fail_read(AccountRead::Memberships);
    let unread = page().await;
    assert_eq!(unread.status, StatusCode::SERVICE_UNAVAILABLE, "{}", unread.body);
    state.accounts.fail_read(None);
    let read = page().await;
    assert!(read.body.contains("You are a member of a team"), "{}", read.body);
}
