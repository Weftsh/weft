//! `weft login` (decision 0013), tried the way whoever reads the browser's history, or a code meant for somebody else,
//! would: no address holds the token, and a code is worth one once, for a minute, to the CLI that made its verifier.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::Method;
use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_contracts::CLI_TOKEN_PATH;

use super::*;
use crate::http::oauth::tests::{Answer, answer, asking, browser, code_in, register, send};
use crate::http::router;
use crate::http::tests::{State, state};

const STATE: &str = "abcdef0123456789abcdef";
const VERIFIER: &str = "the-verifier-this-weft-login-made-and-kept-0123";

fn asked(port: &str, state: &str, challenge: Option<&str>) -> Option<Asked> {
    let text = |t: &str| Some(t.to_owned());
    Cli { port: text(port), state: text(state), challenge: challenge.and_then(text) }.checked()
}

#[test]
fn takes_only_what_the_cli_could_have_made() {
    let taken = asked("50123", STATE, None).unwrap();
    assert_eq!((taken.port, taken.state.as_str(), taken.challenge), (50_123, STATE, None));
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    assert_eq!(asked("50123", STATE, Some(&challenge)).unwrap().challenge, Some(challenge));
    assert_eq!(asked("80", STATE, None), None, "a privileged port");
    assert_eq!(asked("50123", "short", None), None);
    assert_eq!(asked("50123", "abcdef0123456789&evil=1", None), None);
    assert_eq!(Cli { port: None, state: Some(STATE.to_owned()), challenge: None }.checked(), None);
    for not_one in ["", "short", &format!("{}\"><script>", "a".repeat(43)), &"a".repeat(129)] {
        assert_eq!(asked("50123", STATE, Some(not_one)), None, "never read as an older CLI: {not_one}");
    }
}

/// `jar`'s person confirming the page a CLI opened with `more` beside its port and state: where their browser is sent.
async fn confirming(app: &Router, jar: &str, more: &str) -> Answer {
    let form = format!("port=50123&state={STATE}{more}");
    send(app, Method::POST, "/v1/auth/cli", &[("cookie", jar), ("origin", "http://cp.weft.test")], &form)
        .await
}

/// The CLI asking for the token of `code` with `verifier`.
async fn exchanging(app: &Router, code: &str, verifier: &str) -> Answer {
    let body = json!({ "code": code, "verifier": verifier }).to_string();
    send(app, Method::POST, CLI_TOKEN_PATH, &[], &body).await
}

/// `octocat`, a member, having confirmed: the code their browser takes to the CLI.
async fn confirmed(state: &State, app: &Router) -> String {
    let jar = browser(state, "octocat", true).await;
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    code_in(&confirming(app, &jar, &format!("&challenge={challenge}")).await.location())
}

fn refused(answer: &Answer) -> String {
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.body);
    assert!(!answer.body.contains("wbt_"), "{}", answer.body);
    answer.json()["message"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn no_address_holds_the_token_and_the_code_in_one_is_exchanged_for_it_once() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    let page = format!("/v1/auth/cli?port=50123&state={STATE}&challenge={challenge}");
    // Not signed in: through GitHub, and back to the same page with the same challenge.
    let first = send(&app, Method::GET, &page, &[], "").await.location();
    assert_eq!(first, format!("/v1/auth/github?next={}", query_value(&page)));
    let shown = send(&app, Method::GET, &page, &[("cookie", &jar)], "").await;
    assert!(shown.body.contains(&format!("name=\"challenge\" value=\"{challenge}\"")), "{}", shown.body);
    let back = confirming(&app, &jar, &format!("&challenge={challenge}")).await;
    assert_eq!(back.headers[header::CACHE_CONTROL], "no-store");
    let address = back.location();
    let start = format!("http://127.0.0.1:50123/callback?state={STATE}&login=octocat&code=");
    assert!(address.starts_with(&start), "{address}");
    assert!(!address.contains("wbt_") && !address.contains("token"), "{address}");

    let code = code_in(&address);
    let given = exchanging(&app, &code, VERIFIER).await;
    assert_eq!(given.status, StatusCode::OK, "{}", given.body);
    assert_eq!(given.headers[header::CACHE_CONTROL], "no-store");
    let signed_in: CliSignedIn = serde_json::from_str(&given.body).unwrap();
    assert_eq!((signed_in.login.as_str(), signed_in.days), ("octocat", 90));
    assert!(!format!("{signed_in:?}").contains(&signed_in.token), "{signed_in:?}");
    let bearer = format!("Bearer {}", signed_in.token);
    let me = send(&app, Method::GET, "/v1/me", &[("authorization", &bearer)], "").await;
    assert_eq!(me.json()["login"], "octocat");
    let again = refused(&exchanging(&app, &code, VERIFIER).await);
    assert!(again.contains("used already"), "{again}");
}

#[tokio::test]
async fn a_code_read_from_the_browser_is_worth_nothing_to_anyone_but_the_cli_that_asked() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = router(state.clone());
    let code = confirmed(&state, &app).await;
    for verifier in
        ["", "another-verifier-of-forty-three-characters-01", &weft_adapter_crypto::pkce_challenge(VERIFIER)]
    {
        let why = refused(&exchanging(&app, &code, verifier).await);
        assert!(why.contains("another `weft login`"), "{why}");
    }
    for made_up in ["", "a-code", &code[1..], &format!("{code}A")] {
        let why = refused(&exchanging(&app, made_up, VERIFIER).await);
        assert!(why.contains("not this control plane's"), "{why}");
    }
    // Somebody else's tries spend nothing: the CLI still has its minute, to the last millisecond, and no more.
    clock.advance(Duration::from_millis(59_999));
    assert_eq!(exchanging(&app, &code, VERIFIER).await.status, StatusCode::OK);
    let late = confirmed(&state, &app).await;
    clock.advance(Duration::from_secs(60));
    assert!(refused(&exchanging(&app, &late, VERIFIER).await).contains("ran out"));
}

/// An MCP client's code and the CLI's are not each other's (decision 0161), though both are one-minute codes.
#[tokio::test]
async fn an_mcp_clients_code_is_no_cli_code_and_the_clis_is_no_mcp_code() {
    let state = state();
    let app = router(state.clone());
    let code = confirmed(&state, &app).await;
    let jar = browser(&state, "octocat", true).await;
    let redirect = "http://127.0.0.1:50123/callback";
    let client = register(&app, "Claude Code", &[redirect]).await;
    let theirs = answer(&app, &jar, &asking(&client, redirect, "s"), "allow").await.location();
    let mcp_verifier = "a-verifier-of-forty-three-characters-0123456";
    refused(&exchanging(&app, &code_in(&theirs), mcp_verifier).await);
    let as_mcp = crate::http::oauth::tests::exchange(&app, &code, &client, redirect, VERIFIER).await;
    assert_eq!(
        (as_mcp.status, as_mcp.json()["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
}

#[tokio::test]
async fn someone_not_a_member_gets_no_code_and_one_removed_meanwhile_no_token() {
    let state = state();
    let app = router(state.clone());
    let stranger = browser(&state, "monalisa", false).await;
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    for more in [format!("&challenge={challenge}"), String::new()] {
        let back = confirming(&app, &stranger, &more).await.location();
        let told = format!("http://127.0.0.1:50123/callback?state={STATE}&login=monalisa&error=not_a_member");
        assert_eq!(back, told);
    }
    let code = confirmed(&state, &app).await;
    state.accounts().remove_member(&TeamId::first(), "octocat").await.unwrap();
    let why = refused(&exchanging(&app, &code, VERIFIER).await);
    assert!(why.contains("octocat"), "{why}");
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let why = refused(&exchanging(&app, &code, VERIFIER).await);
    assert!(why.contains("used already"), "a refused code is a used one: {why}");
}

/// A CLI from before the code sends no challenge, and still signs in for one release.
#[tokio::test]
async fn an_older_cli_still_takes_its_token_from_the_browser() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let page = format!("/v1/auth/cli?port=50123&state={STATE}");
    let shown = send(&app, Method::GET, &page, &[("cookie", &jar)], "").await;
    assert!(shown.body.contains("Sign the CLI in") && !shown.body.contains("challenge"), "{}", shown.body);
    let back = confirming(&app, &jar, "").await.location();
    let start = format!("http://127.0.0.1:50123/callback?state={STATE}&login=octocat&token=");
    assert!(back.starts_with(&start), "{back}");
    let query = back.split_once('?').unwrap().1;
    let token = form_field(query, "token").unwrap();
    assert_eq!(form_field(query, "days").as_deref(), Some("90"));
    let me = send(&app, Method::GET, "/v1/me", &[("authorization", &format!("Bearer {token}"))], "").await;
    assert_eq!(me.json()["login"], "octocat");
}
