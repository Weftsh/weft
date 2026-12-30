//! A code for the demo at `/oauth/token`, which nobody is given yet: this control plane has no demo, so it is worth no
//! token, whoever sends it. And a code of the kind the release before gave.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{AccountRead, FakeGitHub};
use weft_domain::base64url;
use weft_domain::oauth::{AuthorizationAsk, IssuedCode, authorize};
use weft_ports::Clock;

use super::codes;
use super::tests::{
    Answer, REDIRECT, VERIFIER, allowed, asking, browser, choose, code_in, exchange, register,
};
use crate::http::router;
use crate::http::tests::{State, authed, state};

const CHATGPT: &str = "https://chatgpt.com/connector_platform_oauth_redirect";

/// A code for the demo, sealed as this control plane would.
fn demos(state: &State, client: &str, redirect: &str, nonce: &str) -> String {
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    let ask = AuthorizationAsk {
        response_type: Some("code"),
        client_id: Some(client),
        redirect_uri: Some(redirect),
        code_challenge: Some(&challenge),
        code_challenge_method: Some("S256"),
        ..AuthorizationAsk::default()
    };
    let authorization = authorize(&ask, &[], "http://cp.weft.test").unwrap();
    let code = IssuedCode::for_the_demo(&authorization, state.clock.now(), nonce.to_owned());
    codes::MCP.seal(state, &code)
}

fn assert_refused(answer: &Answer, why: &str) {
    let said = answer.json();
    assert_eq!((answer.status, &said["error"]), (StatusCode::BAD_REQUEST, &json!("invalid_grant")), "{said}");
    assert!(said["error_description"].as_str().unwrap().contains(why), "{why}: {said}");
    assert!(said.get("access_token").is_none(), "{said}");
}

async fn tokens(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/tokens", None).await.1
}

#[tokio::test]
async fn a_demos_code_is_worth_no_token_and_no_account_store_is_asked() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state.clone());
    let client = register(&app, "ChatGPT", &[CHATGPT, "http://127.0.0.1/callback"]).await;
    let read = choose(&app, &jar, &asking(&client, REDIRECT, "s"), "access=read&decision=allow").await;
    let before = tokens(&app).await;
    state.accounts.fail_read(AccountRead::Members);
    // The store does fail whoever asks it, as a person's code does.
    let persons = exchange(&app, &code_in(&read.location()), &client, REDIRECT, VERIFIER).await;
    assert_eq!(persons.status, StatusCode::SERVICE_UNAVAILABLE, "{}", persons.body);
    for redirect in [CHATGPT, REDIRECT] {
        let code = demos(&state, &client, redirect, "n1");
        for _ in 0..2 {
            let refused = exchange(&app, &code, &client, redirect, VERIFIER).await;
            assert_refused(&refused, "this control plane has no demo to let a client in to");
        }
    }
    state.accounts.fail_read(None);
    assert_eq!(tokens(&app).await, before);
}

#[tokio::test]
async fn a_demos_code_that_is_wrong_is_refused_for_that() {
    let clock = Arc::new(weft_adapter_fakes::ManualClock::at(1_000));
    let mut state = state();
    state.clock = Arc::clone(&clock) as _;
    let app = router(state.clone());
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    let other = register(&app, "Other", &["http://127.0.0.1/callback"]).await;
    let code = demos(&state, &client, REDIRECT, "n1");
    let elsewhere = "http://127.0.0.1:50999/callback";
    let not_its = "another-verifier-of-forty-three-characters-0";
    for (client, redirect, verifier, why) in [
        (&other, REDIRECT, VERIFIER, "another client or redirect"),
        (&client, elsewhere, VERIFIER, "another client or redirect"),
        (&client, REDIRECT, not_its, "verifier does not match"),
    ] {
        assert_refused(&exchange(&app, &code, client, redirect, verifier).await, why);
    }
    clock.advance(std::time::Duration::from_secs(60));
    assert_refused(&exchange(&app, &code, &client, REDIRECT, VERIFIER).await, "ran out");
}

/// The very code that is worth a token, sealed to the kind before: only its kind refuses it.
#[tokio::test]
async fn a_code_of_the_kind_the_release_before_gave_is_none() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let jar = browser(&state, "octocat", true).await;
    let app = router(state.clone());
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    let to = allowed(&app, &github, ("octocat", &jar), &asking(&client, REDIRECT, "s")).await;
    let code = code_in(&to);
    let text: Value = codes::MCP.open(&state, &code).unwrap();
    let old = base64url::encode(&state.sealer.seal(&text.to_string(), "mcp-authorization-code v2"));
    let refused = exchange(&app, &old, &client, REDIRECT, VERIFIER).await;
    assert_refused(&refused, "not one this control plane gave");
    let taken = exchange(&app, &code, &client, REDIRECT, VERIFIER).await;
    assert_eq!((taken.status, &taken.json()["scope"]), (StatusCode::OK, &json!("team")), "{}", taken.body);
}
