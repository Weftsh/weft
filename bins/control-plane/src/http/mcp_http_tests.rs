//! MCP at `/v1/mcp` and `/v1/mcp/keyless` (decisions 0161 and 0213): a token from signing in calls tools;
//! no token on `/v1/mcp` gets 401 for OAuth discovery; keyless calculators work on `/v1/mcp/keyless`.

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use super::super::oauth::tests::{Answer, browser, let_in, send};
use super::{ErrorCode, IntoResponse, Json, LARGEST_KEYLESS_ANSWER, read_tool_answer};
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

async fn mcp_keyless(app: &Router, more: &[(&str, &str)], message: &Value) -> Answer {
    send(app, Method::POST, "/v1/mcp/keyless", more, &message.to_string()).await
}

/// `tool` called with `arguments`: what it said, and whether it was an error.
async fn call(app: &Router, token: &str, tool: &str, arguments: Value) -> (String, bool) {
    let asked = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
    said(&mcp(app, Some(token), &[], &asked).await)
}

/// What the tool a call named said, and whether it was an error.
fn said(answered: &Answer) -> (String, bool) {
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
    let listed_body = listed.json();
    let tools = listed_body["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), weft_contracts::OPERATIONS.len());
    let annotations = tools.iter().find(|t| t["name"] == "deploy").unwrap();
    assert_eq!(annotations["annotations"]["readOnlyHint"], false);
    assert_eq!(annotations["annotations"]["openWorldHint"], true);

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
async fn without_a_token_slash_v1_mcp_is_401_and_keyless_path_serves_calculators() {
    let state = state();
    let app = router(state.clone());
    // OAuth 2.1 discovery: initialize without a credential is 401 (decision 0161).
    let none = mcp(&app, None, &[], &hello()).await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED, "{}", none.body);
    let challenge = none.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert_eq!(challenge, format!("Bearer resource_metadata=\"{METADATA}\""));

    let listed = mcp_keyless(&app, &[], &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    let listed_body = listed.json();
    let tools = listed_body["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), weft_contracts::keyless_mcp::KEYLESS_TOOLS.len());
    assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true));

    let savings = json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "vercel_savings", "arguments": {"team_seats": "2", "monthly_bandwidth_gb": "100"}}
    });
    let answered = mcp_keyless(&app, &[], &savings).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    assert_eq!(answered.json()["result"]["isError"], false, "{}", answered.body);

    // Management tool on the keyless path (even with missing args) gets 401, not a 200 validation error.
    let deploy = json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "create_project", "arguments": {}}
    });
    let refused = mcp_keyless(&app, &[], &deploy).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{}", refused.body);
    let challenge = refused.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert_eq!(challenge, format!("Bearer resource_metadata=\"{METADATA}\""));

    let wrong = mcp(&app, Some("wft_not-a-token-this-control-plane-made"), &[], &hello()).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let challenge = wrong.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert_eq!(challenge, format!("Bearer error=\"invalid_token\", resource_metadata=\"{METADATA}\""));
    let jar = browser(&state, "octocat", true).await;
    let cookie = mcp(&app, None, &[("cookie", &jar)], &hello()).await;
    assert_eq!(cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&app, Method::GET, "/v1/mcp", &[], "").await.status, StatusCode::METHOD_NOT_ALLOWED);
    let discovery = send(&app, Method::GET, "/.well-known/mcp.json", &[], "").await;
    assert_eq!(discovery.status, StatusCode::OK, "{}", discovery.body);
    assert!(discovery.body.contains("streamable-http") && discovery.body.contains("keyless_url"));
    assert_eq!(discovery.json()["transport"]["health"], "http://cp.weft.test/healthz");
}

#[tokio::test]
async fn keyless_rate_limits_are_isolated_per_forwarded_ip() {
    let app = router(state());
    let savings = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "vercel_savings", "arguments": {"team_seats": 1, "monthly_bandwidth_gb": 10}}
    });
    // Exhaust the 30/min bucket for 203.0.113.10 (vercel_savings limiter). MCP wraps 429 as isError.
    let mut limited = false;
    for _ in 0..40 {
        let answered = mcp_keyless(&app, &[("x-forwarded-for", "203.0.113.10")], &savings).await;
        assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
        if answered.json()["result"]["isError"] == json!(true) {
            let (said, _) = said(&answered);
            assert!(said.starts_with("`vercel_savings` is called too often: try again in "), "{said}");
            assert!(said.ends_with(" (rate_limited)"), "{said}");
            limited = true;
            break;
        }
    }
    assert!(limited, "expected 203.0.113.10 to hit the keyless rate limit");
    let other = mcp_keyless(&app, &[("x-forwarded-for", "203.0.113.20")], &savings).await;
    assert_eq!(other.status, StatusCode::OK, "another IP must keep its own bucket: {}", other.body);
    assert_eq!(other.json()["result"]["isError"], false, "{}", other.body);
}

/// `vercel_json_check` asked of `document`, as a client writes the call.
fn check_of(document: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"vercel_json_check","arguments":{{"vercel_json":{document}}}}}}}"#
    )
}

#[tokio::test]
async fn keyless_mcp_refuses_a_body_larger_than_its_largest_tool_takes() {
    let app = router(state());
    // Seven bytes a value: 2 MB of these once took 575 MB to read, for anyone and never counted.
    let many = check_of(&format!("[{}]", vec![r#"{"":0}"#; 20_000].join(",")));
    let refused = send(&app, Method::POST, "/v1/mcp/keyless", &[], &many).await;
    assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", refused.body);

    // The largest vercel.json the tool itself takes still goes through, whichever way the client writes it.
    let object = |length: usize| format!(r#"{{"framework":"{}"}}"#, "a".repeat(length));
    let largest = object(65_536 - r#"{"vercel_json":{"framework":""}}"#.len());
    let as_text = object(65_536 - r#"{"vercel_json":"{\"framework\":\"\"}"}"#.len());
    for document in [largest, serde_json::to_string(&as_text).unwrap()] {
        let checked = send(&app, Method::POST, "/v1/mcp/keyless", &[], &check_of(&document)).await;
        assert_eq!(checked.status, StatusCode::OK, "{}", checked.body);
        assert_eq!(checked.json()["result"]["isError"], false, "{}", checked.body);
    }
}

#[tokio::test]
async fn every_keyless_message_is_counted_whatever_it_says() {
    let app = router(state());
    let from = |address: &'static str| [("x-forwarded-for", address)];
    // Not a message at all, which no tool ever counted.
    let mut answered = 0;
    let refused = loop {
        let said = send(&app, Method::POST, "/v1/mcp/keyless", &from("203.0.113.30"), "{").await;
        if said.status != StatusCode::OK || answered == 2_000 {
            break said;
        }
        answered += 1;
    };
    // A few more on a slow machine, as one comes back every fifth of a second.
    assert!(answered >= 300, "{answered}");
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS, "after {answered}: {}", refused.body);
    assert!(refused.body.contains("rate_limited"), "{}", refused.body);
    assert_eq!(refused.headers[header::RETRY_AFTER], "1");
    let other = mcp_keyless(&app, &from("203.0.113.31"), &hello()).await;
    assert_eq!(other.status, StatusCode::OK, "another address keeps its own: {}", other.body);
}

#[tokio::test]
async fn a_signed_in_client_sends_the_largest_variable_a_project_holds() {
    let app = router(state());
    let made = call(&app, TOKEN, "create_project", json!({"name": "shop", "repo": "acme/shop"})).await;
    assert!(!made.1, "{}", made.0);
    // 64 KB is the longest value; a control character is six bytes in JSON, the most any takes.
    let value = "\u{1}".repeat(64 * 1024);
    let (said, failed) =
        call(&app, TOKEN, "set_env", json!({"name": "shop", "key": "LONG", "value": value})).await;
    assert!(!failed, "{said}");
}

#[tokio::test]
async fn every_keyless_tool_says_what_was_wrong_with_what_it_was_sent() {
    let app = router(state());
    let refused = [
        ("vercel_savings", json!({"team_seats": 0, "monthly_bandwidth_gb": 1}), "`team_seats` must be"),
        ("vercel_json_check", json!({"vercel_json": [1]}), "`vercel_json` must be a JSON object"),
        ("vps_size", json!({"framework": "next", "productions": 0}), "`productions` must be"),
        ("nextjs_dockerfile", json!({"node_major": 19}), "`node_major` must be 20 or 22"),
        ("domain_check", json!({"domain": " "}), "`domain` must be"),
    ];
    let tried: Vec<&str> = refused.iter().map(|(tool, ..)| *tool).collect();
    for tool in weft_contracts::keyless_mcp::KEYLESS_TOOLS {
        assert!(tried.contains(&tool.name), "try what {} refuses here", tool.name);
    }
    for (tool, arguments, why) in refused {
        let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
        let (said, failed) = said(&mcp_keyless(&app, &[], &asked).await);
        assert!(failed && said.contains(why) && said.ends_with("(invalid_input)"), "{tool}: {said}");
    }
}

/// "The control plane answered 413 (internal)" once, which invites sending again what can never pass.
#[tokio::test]
async fn a_keyless_tool_sent_more_than_it_takes_says_how_much_that_is() {
    let app = router(state());
    for (tool, most, arguments) in [
        ("vercel_json_check", 64, json!({"vercel_json": {"framework": "a".repeat(65_536)}})),
        ("domain_check", 4, json!({"domain": "a".repeat(4_096)})),
    ] {
        let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
        let (said, failed) = said(&mcp_keyless(&app, &[], &asked).await);
        let wanted = format!("`{tool}` takes {most} KB at most: send it less (invalid_input)");
        assert!(failed && said == wanted, "{said}");
    }
}

#[tokio::test]
async fn a_keyless_answer_larger_than_a_client_reads_is_never_parsed() {
    let tool = weft_contracts::keyless_mcp::find("vercel_json_check").unwrap();
    let answer = |length: usize| Json(json!("a".repeat(length - 2))).into_response();
    let read = read_tool_answer(tool, answer(LARGEST_KEYLESS_ANSWER)).await;
    assert_eq!(read.unwrap().as_str().map(str::len), Some(LARGEST_KEYLESS_ANSWER - 2));
    let refused = read_tool_answer(tool, answer(LARGEST_KEYLESS_ANSWER + 1)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert!(refused.message.contains("`vercel_json_check`"), "{}", refused.message);
}

#[tokio::test]
async fn keyless_invalid_tool_input_is_invalid_input_not_internal() {
    let app = router(state());
    // Out-of-range node_major reaches /api/tools/nextjs-dockerfile as 400 `{ error, fields }`.
    let asked = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "nextjs_dockerfile", "arguments": {"node_major": 18}}
    });
    let answered = mcp_keyless(&app, &[], &asked).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    let result = &answered.json()["result"];
    assert_eq!(result["isError"], true, "{}", answered.body);
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("(invalid_input)"), "expected (invalid_input), got: {text}");
    assert!(
        text.contains("node_major") && text.contains("must be 20 or 22"),
        "expected field detail, got: {text}"
    );
    assert!(!text.contains("(internal)"), "must not fall back to (internal): {text}");
}

#[tokio::test]
async fn mcp_keyless_passes_node_major_through_to_nextjs_dockerfile() {
    let app = router(state());
    for major in [20_u64, 22] {
        let asked = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "nextjs_dockerfile", "arguments": {"node_major": major}}
        });
        let answered = mcp_keyless(&app, &[], &asked).await;
        assert_eq!(answered.status, StatusCode::OK, "{major}: {}", answered.body);
        let body = answered.json();
        let text = body["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(
            text.contains(&format!("FROM node:{major}-alpine")),
            "node_major {major} must reach the Dockerfile, got: {text}"
        );
    }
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
            mcp_keyless(&app, &from, &hello()).await.status,
            StatusCode::FORBIDDEN,
            "{origin} keyless"
        );
    }
    let here = [("origin", "http://cp.weft.test")];
    assert_eq!(mcp(&app, Some(&token), &here, &hello()).await.status, StatusCode::OK);
    let old = [("mcp-protocol-version", "2024-11-05")];
    assert_eq!(mcp(&app, Some(&token), &old, &hello()).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn mcp_host_gets_its_own_resource_metadata_and_health_when_mcp_url_is_set() {
    let mut state = state();
    state.mcp_url = Some("https://mcp.weft.test".to_owned());
    let app = router(state);
    let meta = send(
        &app,
        Method::GET,
        "/.well-known/oauth-protected-resource/v1/mcp",
        &[("host", "mcp.weft.test")],
        "",
    )
    .await;
    assert_eq!(meta.status, StatusCode::OK, "{}", meta.body);
    assert_eq!(meta.json()["resource"], "https://mcp.weft.test/v1/mcp");
    let discovery = send(&app, Method::GET, "/.well-known/mcp.json", &[("host", "mcp.weft.test")], "").await;
    assert_eq!(discovery.json()["transport"]["url"], "https://mcp.weft.test/v1/mcp");
    assert_eq!(discovery.json()["transport"]["keyless_url"], "https://mcp.weft.test/v1/mcp/keyless");
    assert_eq!(discovery.json()["transport"]["health"], "https://mcp.weft.test/healthz");
    let introduced = mcp(&app, None, &[("host", "mcp.weft.test")], &hello()).await;
    assert_eq!(introduced.status, StatusCode::UNAUTHORIZED);
    let challenge = introduced.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(
        challenge.contains("https://mcp.weft.test/.well-known/oauth-protected-resource/v1/mcp"),
        "{challenge}"
    );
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
