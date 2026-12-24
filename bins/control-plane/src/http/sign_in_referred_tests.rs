//! Whom a referral link counts as they sign in (decision 0197), while the store does not answer.

use axum::http::StatusCode;
use weft_domain::GitHubLogin;

use super::super::reused_login_tests::{api, signing_in, signs_in, signs_in_from};

/// Someone long on a team signs in by a referral link in the moment their teams cannot be read: whether the team is new
/// is not known, so it is nobody's referral, and they are signed in all the same.
#[tokio::test]
async fn a_team_is_not_referred_while_it_cannot_be_read_whether_it_is_new() {
    let (state, github) = signing_in(true);
    let (bob, alice) = ((8, "bob"), GitHubLogin::parse("alice").unwrap());
    signs_in(&state, &github, bob).await;
    let link = format!("/v1/auth/github?ref={}", state.referrals().ensure_code(&alice).await.unwrap().code);
    state.accounts.fail_once();
    let (browser, landed) = signs_in_from(&state, &github, bob, &link).await;
    assert_eq!(landed, "/");
    assert_eq!(api(&state, &browser, "/v1/me").await.0, StatusCode::OK, "signed in all the same");
    assert_eq!(state.referrals().show(&alice).await.unwrap().stats.signed_up, 0, "and nobody was referred");
    // The same link does count someone new.
    signs_in_from(&state, &github, (9, "carol"), &link).await;
    assert_eq!(state.referrals().show(&alice).await.unwrap().stats.signed_up, 1);
}
