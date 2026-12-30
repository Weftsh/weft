//! The link into the demo, as a browser follows it: signed out, signed in, in the demo already, and sent by another site.

use std::sync::Arc;

use axum::http::{HeaderValue, Method, StatusCode, header};
use weft_adapter_fakes::{AccountRead, FakeGitHub};
use weft_contracts::demo::OFFERED_HEADER;

use super::super::oauth::tests::{browser, send as ask};
use super::super::sign_in_tests::{get, send};
use crate::http::router;
use crate::http::tests::state;
use crate::state::{AppState, InMemory};

const LINK: &str = "/v1/auth/demo";

fn plane(on: bool) -> AppState<InMemory> {
    let mut state = state().with_github(Arc::new(FakeGitHub::default()));
    state.demo = on;
    state
}

/// Follows the link with the cookies in `jar`: the status, where it leads, and what it set.
async fn follows(state: &AppState<InMemory>, jar: &str) -> (StatusCode, Option<String>, Vec<String>) {
    let mut request = get(LINK);
    request.headers_mut().insert(header::COOKIE, HeaderValue::from_str(jar).unwrap());
    let (status, location, set, _) = send(state, request).await;
    (status, location, set)
}

/// The value `set` gives the cookie `name`, for 12 hours.
fn given<'a>(set: &'a [String], name: &str, scripts_read_it: bool) -> &'a str {
    let cookie = set.iter().find_map(|one| one.strip_prefix(name)?.strip_prefix('=')).expect(name);
    let (value, rest) = cookie.split_once(';').unwrap();
    let http_only = if scripts_read_it { "" } else { "; HttpOnly" };
    assert_eq!(rest, format!(" Path=/; Max-Age=43200{http_only}; SameSite=Lax"), "{name}");
    value
}

#[tokio::test]
async fn gives_a_browser_nobody_is_signed_in_to_a_session_and_a_mark_of_its_own_each_time() {
    let state = plane(true);
    let mut jar = String::new();
    let mut seen = std::collections::BTreeSet::new();
    // Signed out, then in the demo already, then with a session that is over.
    for before in ["", "the last one's", "weft_session=wbt_over"] {
        let sent = if before == "the last one's" { jar.clone() } else { before.to_owned() };
        let (status, location, set) = follows(&state, &sent).await;
        assert_eq!((status, location.as_deref()), (StatusCode::SEE_OTHER, Some("/")), "{before}");
        let (session, mark) = (given(&set, "weft_session", false), given(&set, "weft_mark", true));
        assert!(session.starts_with("demo_") && mark.starts_with("demo_"), "{session} {mark}");
        assert!(!mark.contains(session.trim_start_matches("demo_")), "the mark gives the session away");
        assert!(seen.insert(session.to_owned()) && seen.insert(mark.to_owned()), "used before: {set:?}");
        jar = format!("weft_session={session}; weft_mark={mark}");
        let me = ask(&router(state.clone()), Method::GET, "/v1/me", &[("cookie", &jar)], "").await;
        assert!(me.status == StatusCode::OK && me.body.contains("made-up sample data"), "{}", me.body);
    }
}

/// The attack: another site sends somebody signed in here to the link. A member, and somebody on no team.
#[tokio::test]
async fn leaves_a_browser_that_is_signed_in_as_it_is() {
    for on_a_team in [true, false] {
        let state = plane(true);
        let jar = browser(&state, "octocat", on_a_team).await;
        let answered = follows(&state, &jar).await;
        assert_eq!(answered, (StatusCode::SEE_OTHER, Some("/".to_owned()), vec![]), "on a team: {on_a_team}");
    }
}

#[tokio::test]
async fn changes_nothing_and_says_so_when_it_cannot_tell_who_is_signed_in() {
    let state = plane(true);
    let jar = browser(&state, "octocat", true).await;
    state.accounts.fail_read(AccountRead::Session);
    let mut request = get(LINK);
    request.headers_mut().insert(header::COOKIE, jar.parse().unwrap());
    let (status, _, set, body) = send(&state, request).await;
    assert_eq!((status, set), (StatusCode::SERVICE_UNAVAILABLE, vec![]));
    for said in ["The demo did not open", "it changed nothing", "href=\"/v1/auth/demo\"", "href=\"/\""] {
        assert!(body.contains(said), "{said}: {body}");
    }
}

#[tokio::test]
async fn is_not_there_where_the_demo_is_off() {
    let (status, _, set) = follows(&plane(false), "").await;
    assert_eq!((status, set), (StatusCode::NOT_FOUND, vec![]));
}

/// The sign-in page asks who is signed in, and nothing more.
#[tokio::test]
async fn the_answer_that_nobody_is_signed_in_says_whether_there_is_a_demo() {
    for on in [true, false] {
        let app = router(plane(on));
        let says = async |path: &str, headers: &[(&str, &str)]| {
            let sent = ask(&app, Method::GET, path, headers, "").await;
            assert_eq!(sent.status, StatusCode::UNAUTHORIZED, "{path}");
            sent.headers.contains_key(OFFERED_HEADER)
        };
        assert_eq!(says("/v1/me", &[]).await, on);
        assert!(!says("/v1/projects", &[]).await, "no other operation says it");
        assert!(!says("/v1/me", &[("authorization", "Bearer x")]).await, "nor is a program told");
    }
}
