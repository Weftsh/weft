//! Two copies of the control plane on one real Postgres: neither remembers who a browser's session belongs to, so what
//! one of them ends is over on the other's very next request.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use weft_adapter_fakes::ManualClock;
use weft_domain::{SESSION_LENGTH, TeamId};

use super::super::session_tests::{cookie, send, signed_in};
use super::relay::new_database;
use super::teams::plane;
use crate::http::router;
use crate::state::{AppState, Postgres};

/// One copy, and another whose clock the test moves.
async fn copies(database: &str) -> (AppState<Postgres>, Router, Arc<ManualClock>) {
    let (one, mut other) = (plane(database).await, plane(database).await);
    let clock = Arc::new(ManualClock::at(one.clock.now().as_millis()));
    other.clock = clock.clone();
    (one, router(other), clock)
}

/// What a copy answers the browser that asks who it is.
async fn whoami(app: &Router, session: &str) -> (StatusCode, String) {
    let jar = cookie(session);
    let sent = send(app, Method::GET, "/v1/me", &[(header::COOKIE, &jar)], None).await;
    (sent.status, String::from_utf8(sent.body).unwrap())
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

#[tokio::test]
async fn a_browser_signed_out_on_one_copy_is_signed_out_on_the_others_next_request() {
    let (one, other, _) = copies(&new_database("signs_out").await).await;
    one.accounts().add_member(&team("team_a"), "octocat").await.unwrap();
    let (session, stays) = (signed_in(&one, "octocat").await, signed_in(&one, "octocat").await);
    assert_eq!(whoami(&other, &session).await.0, StatusCode::OK);
    one.accounts().sign_out(&session).await.unwrap();
    let (status, said) = whoami(&other, &session).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{said}");
    assert_eq!(whoami(&other, &stays).await.0, StatusCode::OK, "their other browser stays signed in");
}

#[tokio::test]
async fn a_member_removed_on_one_copy_acts_for_the_team_no_more_on_the_others_next_request() {
    let (one, other, _) = copies(&new_database("removes").await).await;
    for of in ["team_a", "team_b"] {
        one.accounts().add_member(&team(of), "octocat").await.unwrap();
    }
    let session = signed_in(&one, "octocat").await;
    let (status, said) = whoami(&other, &session).await;
    assert!(status == StatusCode::OK && said.contains("team_a"), "{said}");
    one.accounts().remove_member(&team("team_a"), "octocat").await.unwrap();
    let (status, said) = whoami(&other, &session).await;
    assert!(status == StatusCode::OK && said.contains("team_b") && !said.contains("team_a"), "{said}");
    one.accounts().remove_member(&team("team_b"), "octocat").await.unwrap();
    let (status, said) = whoami(&other, &session).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{said}");
    assert!(said.contains("signed in with GitHub as octocat, who is not a member of a team yet"), "{said}");
}

#[tokio::test]
async fn a_session_that_runs_out_is_over_on_the_next_request() {
    let (one, other, clock) = copies(&new_database("runs_out").await).await;
    one.accounts().add_member(&team("team_a"), "octocat").await.unwrap();
    let session = signed_in(&one, "octocat").await;
    clock.advance(SESSION_LENGTH - std::time::Duration::from_millis(1));
    assert_eq!(whoami(&other, &session).await.0, StatusCode::OK, "its last moment");
    clock.advance(std::time::Duration::from_millis(1));
    let (status, said) = whoami(&other, &session).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{said}");
}
