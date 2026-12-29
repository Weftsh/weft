//! Each server's calls signed with the key pair its agent keeps (decision 0181): the attacks someone holding a copy of
//! the server's key, or of its install, could try through the agent API.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::Ed25519Signer;
use weft_application::ServerKeys;
use weft_domain::call_key::{KEY_HEADER, SIGNATURE_HEADER};
use weft_domain::{ServerId, TeamId};
use weft_testkit::{TracedEvent, heard_on_every_thread, traced_through};

use super::super::call_signature::tests::sign;
use super::super::router;
use super::super::tests::{AGENT_TOKEN, State, held_to_the_document, state};

/// The test clock's time (`tests::state`), which a signature is checked against.
const NOW: u64 = 1_000;

fn keys(state: &State) -> (String, String) {
    let (team, server) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    (keys.issue(&team, &server), keys.issue_install(&team, &server, 5))
}

/// A call to `path` with `key`, signed with `agent`'s key pair when given, and the answer.
async fn call(
    app: &axum::Router,
    (method, path): (Method, &str),
    body: Option<Value>,
    key: &str,
    agent: Option<&Ed25519Signer>,
) -> (StatusCode, Value) {
    let (bearer, body) = (format!("Bearer {key}"), body.map(|body| body.to_string()).unwrap_or_default());
    let signed = agent.map(|agent| sign(agent, method.as_str(), path, body.as_bytes(), &bearer, NOW));
    let request = Request::builder().method(method.clone()).uri(path).header(header::AUTHORIZATION, &bearer);
    let request =
        signed.into_iter().flatten().fold(request, |request, (name, value)| request.header(name, value));
    let request = request.header(header::CONTENT_TYPE, "application/json").body(Body::from(body)).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let answer = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    held_to_the_document(&method, path, status, &answer);
    (status, answer)
}

fn claim() -> (Method, &'static str) {
    (Method::POST, "/v1/agent/claim")
}

fn said(answer: &Value) -> &str {
    answer["message"].as_str().unwrap_or_default()
}

/// Once an install binds its agent's key pair, the server's own key, copied from the agent's folder or a log, opens
/// none of the agent API unsigned or signed by anyone else: not its work, its routing table nor its bucket's secret.
#[tokio::test]
async fn the_servers_own_key_opens_nothing_without_its_agents_key_pair() {
    let state = state();
    let app = router(state.clone());
    let (own, install) = keys(&state);
    let (agent, thief) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let hello = json!({"server": "srv_1"});
    assert_eq!(call(&app, claim(), Some(hello.clone()), &install, Some(&agent)).await.0, StatusCode::OK);
    for (route, body) in [
        (claim(), Some(hello.clone())),
        ((Method::GET, "/v1/agent/routes?server=srv_1"), None),
        ((Method::GET, "/v1/agent/storage"), None),
        ((Method::GET, "/v1/agent/services"), None),
        ((Method::POST, "/v1/agent/services"), Some(json!({"server": "srv_1"}))),
        ((Method::POST, "/v1/agent/logs"), Some(json!({"server": "srv_1", "lines": []}))),
    ] {
        let path = route.1;
        let (status, answer) = call(&app, route.clone(), body.clone(), &own, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} unsigned: {answer}");
        assert!(said(&answer).contains("srv_1's key unsigned"), "{answer}");
        let (status, answer) = call(&app, route.clone(), body.clone(), &own, Some(&thief)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} signed by another: {answer}");
        assert!(said(&answer).contains("signed with another key pair"), "{answer}");
        let (status, answer) = call(&app, route, body, &own, Some(&agent)).await;
        assert!(status.is_success(), "{path} signed by its agent: {status} {answer}");
    }
}

/// An install key is answered only on a signed call, so whoever copies an install from its files before the agent
/// starts cannot take it with an agent that signs nothing.
#[tokio::test]
async fn an_install_key_is_never_answered_unsigned() {
    let state = state();
    let app = router(state.clone());
    let (_, install) = keys(&state);
    let (status, answer) = call(&app, claim(), Some(json!({"server": "srv_1"})), &install, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{answer}");
    assert!(said(&answer).contains("signed with the key pair the agent makes"), "{answer}");
}

/// An install key used a second time, by another agent, may be a stolen copy of the install: the operator finds the
/// refusal in the log by its level, by the server and the team it was for, and by the request it answered.
#[tokio::test]
async fn an_install_key_used_twice_is_a_warning_that_names_the_server_and_its_team() {
    heard_on_every_thread();
    let state = state();
    let app = router(state.clone());
    let (_, install) = keys(&state);
    let (agent, thief) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let hello = || Some(json!({"server": "srv_1"}));
    assert_eq!(call(&app, claim(), hello(), &install, Some(&agent)).await.0, StatusCode::OK);
    let again = call(&app, claim(), hello(), &install, Some(&thief));
    let ((status, answer), lines) = traced_through(again).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{answer}");
    let about_the_key = |line: &&TracedEvent| line.message().contains("install key");
    let [line] = lines.iter().filter(about_the_key).collect::<Vec<_>>()[..] else {
        panic!("one line about the key: {lines:?}")
    };
    assert_eq!(line.level, "WARN");
    let mut fields = line.fields.clone();
    let message = fields.remove("message").unwrap();
    let named = [("server", "srv_1"), ("team", "team_default")];
    assert_eq!(fields, named.map(|(name, value)| (name.to_owned(), value.to_owned())).into());
    assert!(!message.contains("srv_1") && !message.contains("team_default"), "{message}");
    assert!(line.span("request").is_some_and(|request| request.fields.contains_key("id")), "{line:?}");
}

/// A server installed before call keys keeps calling unsigned until its agent first signs, which binds that key pair;
/// from then on the server's key alone, or signed by another, opens nothing.
#[tokio::test]
async fn a_server_installed_before_call_keys_binds_at_its_first_signed_call() {
    let state = state();
    let app = router(state.clone());
    let (own, _) = keys(&state);
    let (agent, thief) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let hello = || Some(json!({"server": "srv_1"}));
    assert_eq!(call(&app, claim(), hello(), &own, None).await.0, StatusCode::OK, "unsigned until it signs");
    assert_eq!(call(&app, claim(), hello(), &own, Some(&agent)).await.0, StatusCode::OK);
    assert_eq!(call(&app, claim(), hello(), &own, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, claim(), hello(), &own, Some(&thief)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, claim(), hello(), &own, Some(&agent)).await.0, StatusCode::OK);
}

/// A signed call read on the wire and sent again with another body, or by another server's key, is refused: a
/// signature covers the one call it was made for.
#[tokio::test]
async fn a_signed_call_sent_on_with_another_body_or_key_is_refused() {
    let state = state();
    let app = router(state.clone());
    let (own, install) = keys(&state);
    let agent = Ed25519Signer::ephemeral();
    assert_eq!(
        call(&app, claim(), Some(json!({"server": "srv_1"})), &install, Some(&agent)).await.0,
        StatusCode::OK
    );
    let (bearer, body) = (format!("Bearer {own}"), json!({"server": "srv_1"}).to_string());
    let read_on_the_wire = sign(&agent, "POST", "/v1/agent/claim", body.as_bytes(), &bearer, NOW);
    let other = ServerKeys { auth: state.server_keys.as_ref() }
        .issue(&TeamId::first(), &ServerId::parse("srv_2").unwrap());
    for (key, body) in
        [(own.as_str(), r#"{"server":"srv_1","succeeded":true}"#), (other.as_str(), body.as_str())]
    {
        let request = Request::post("/v1/agent/claim").header(header::AUTHORIZATION, format!("Bearer {key}"));
        let request =
            read_on_the_wire.iter().fold(request, |request, (name, value)| request.header(*name, value));
        let request =
            request.header(header::CONTENT_TYPE, "application/json").body(Body::from(body.to_owned()));
        let response = app.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{key}: {body}");
    }
}

/// The operator's agent token, for an agent they started by hand, stays a bearer token of theirs alone: what an agent
/// signs is not asked of it.
#[tokio::test]
async fn the_operators_agent_token_needs_no_signature() {
    let app = router(state());
    let request = Request::post("/v1/agent/claim")
        .header(header::AUTHORIZATION, format!("Bearer {AGENT_TOKEN}"))
        .header(KEY_HEADER, "ed25519:00")
        .header(SIGNATURE_HEADER, "1.AA")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"server": "srv_1"}).to_string()))
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::OK);
}
