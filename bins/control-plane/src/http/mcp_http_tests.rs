//! MCP at `/v1/mcp` (decision 0161), tried as a client and as an attacker: a token from signing in calls tools; no
//! token, a wrong or revoked one, a browser's cookie or another site's page gets nothing; an agent token reaches what
//! it reaches and no more.

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use super::super::oauth::tests::{Answer, browser, let_in, send};
use crate::http::router;
use crate::http::tests::{TOKEN, state};

const METADATA: &str = "http://cp.weft.test/.well-known/oauth-protected-resource/v1/mcp";

/// `message` posted to `/v1/mcp` with `token` and `more` headers.
async fn mcp(app: &Router, token: Option<&str>, more: &[(&str, &str)], message: &Value) -> Answer {
    let bearer = token.map(|token| format!("Bearer {token}"));
    let mut headers: Vec<(&str, &str)> = bearer.iter().map(|b| ("authorization", b.as_str())).collect();
    headers.extend_from_slice(more);
    send(app, Method::POST, "/v1/mcp", &headers, &message.to_string()).await
}

/// `tool` called with `arguments`: what it said, and whether it was an error.
async fn call(app: &Router, token: &str, tool: &str, arguments: Value) -> (String, bool) {
    let asked = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
    let answered = mcp(app, Some(token), &[], &asked).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    let result = &answered.json()["result"];
    (result["content"][0]["text"].as_str().unwrap_or_default().to_owned(), result["isError"] == json!(true))
}

fn hello() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}})
}

#[tokio::test]
async fn a_client_signed_in_through_the_browser_calls_tools_as_its_member() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let introduced = mcp(&app, Some(&token), &[], &hello()).await;
    assert_eq!(introduced.status, StatusCode::OK);
    assert_eq!(introduced.headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(introduced.json()["result"]["protocolVersion"], "2025-11-25");
    let speaks = [("mcp-protocol-version", "2025-11-25")];
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(mcp(&app, Some(&token), &speaks, &initialized).await.status, StatusCode::ACCEPTED);
    let listed =
        mcp(&app, Some(&token), &speaks, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    let tools = listed.json()["result"]["tools"].as_array().unwrap().len();
    assert_eq!(tools, weft_contracts::OPERATIONS.len());

    let (me, failed) = call(&app, &token, "whoami", json!({})).await;
    assert!(!failed && me.contains("octocat"), "{me}");
    let (made, failed) =
        call(&app, &token, "create_project", json!({"name": "shop", "repo": "acme/shop"})).await;
    assert!(!failed, "{made}");
    let listed =
        send(&app, Method::GET, "/v1/projects", &[("authorization", &format!("Bearer {TOKEN}"))], "").await;
    assert!(listed.body.contains("\"shop\""), "the project a tool made is the team's: {}", listed.body);
}

#[tokio::test]
async fn says_where_to_sign_in_to_a_client_without_a_token_that_works() {
    let state = state();
    let app = router(state.clone());
    let none = mcp(&app, None, &[], &hello()).await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);
    let challenge = none.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert_eq!(challenge, format!("Bearer resource_metadata=\"{METADATA}\""));
    let wrong = mcp(&app, Some("wft_not-a-token-this-control-plane-made"), &[], &hello()).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let challenge = wrong.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert_eq!(challenge, format!("Bearer error=\"invalid_token\", resource_metadata=\"{METADATA}\""));
    // A browser signed in here sends its cookie, and is told the same: MCP takes a bearer token alone.
    let jar = browser(&state, "octocat", true).await;
    let cookie = mcp(&app, None, &[("cookie", &jar)], &hello()).await;
    assert_eq!(cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&app, Method::GET, "/v1/mcp", &[], "").await.status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn another_sites_page_and_a_version_it_does_not_speak_get_nothing() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    for origin in ["https://evil.example", "http://cp.weft.test.evil.example"] {
        let from = [("origin", origin)];
        assert_eq!(mcp(&app, Some(&token), &from, &hello()).await.status, StatusCode::FORBIDDEN, "{origin}");
        assert_eq!(
            mcp(&app, None, &from, &hello()).await.status,
            StatusCode::FORBIDDEN,
            "{origin} with no token"
        );
    }
    let here = [("origin", "http://cp.weft.test")];
    assert_eq!(mcp(&app, Some(&token), &here, &hello()).await.status, StatusCode::OK);
    let old = [("mcp-protocol-version", "2024-11-05")];
    assert_eq!(mcp(&app, Some(&token), &old, &hello()).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_agent_token_calls_only_what_it_reaches_and_nothing_once_revoked() {
    let app = router(state());
    let operator = format!("Bearer {TOKEN}");
    let auth = [("authorization", operator.as_str())];
    send(
        &app,
        Method::POST,
        "/v1/projects",
        &auth,
        &json!({"name": "shop", "repo": "acme/shop"}).to_string(),
    )
    .await;
    let made =
        send(&app, Method::POST, "/v1/tokens", &auth, &json!({"name": "ci", "project": "shop"}).to_string())
            .await;
    let (id, agent) =
        (made.json()["id"].as_str().unwrap().to_owned(), made.json()["token"].as_str().unwrap().to_owned());
    let (shop, failed) = call(&app, &agent, "get_project", json!({"name": "shop"})).await;
    assert!(!failed, "{shop}");
    let (refused, failed) =
        call(&app, &agent, "create_project", json!({"name": "other", "repo": "acme/other"})).await;
    assert!(failed && refused.contains("forbidden"), "{refused}");
    send(&app, Method::DELETE, &format!("/v1/tokens/{id}"), &auth, "").await;
    assert_eq!(mcp(&app, Some(&agent), &[], &hello()).await.status, StatusCode::UNAUTHORIZED);
}
