//! MCP `2026-07-28` surface: discover, elicitation, tasks, resources, skills — backwards-compatible
//! with legacy `initialize` clients that omit per-call `_meta` capabilities.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::oauth::tests::{Answer, let_in, send};
use crate::http::router;
use crate::http::tests::state;

async fn mcp(app: &Router, token: &str, message: &Value) -> Answer {
    let bearer = format!("Bearer {token}");
    send(app, Method::POST, "/v1/mcp", &[("authorization", &bearer)], &message.to_string()).await
}

fn caps_form_url_tasks() -> Value {
    json!({
        "elicitation": { "form": {}, "url": {} },
        "extensions": { "io.modelcontextprotocol/tasks": {} }
    })
}

fn meta(caps: &Value) -> Value {
    json!({ "io.modelcontextprotocol/clientCapabilities": caps })
}

#[tokio::test]
async fn discover_advertises_2026_07_28_and_initialize_still_works() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let discovered =
        mcp(&app, &token, &json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover"})).await;
    assert_eq!(discovered.status, StatusCode::OK, "{}", discovered.body);
    let discovered_body = discovered.json();
    let versions = discovered_body["result"]["supportedVersions"].as_array().unwrap();
    assert!(versions.iter().any(|v| v == "2026-07-28"));
    assert!(versions.iter().any(|v| v == "2025-11-25"));
    let legacy = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
    )
    .await;
    let legacy_body = legacy.json();
    assert_eq!(legacy_body["result"]["protocolVersion"], "2025-11-25");
    assert!(legacy_body["result"]["capabilities"]["tools"].is_object());
}

#[tokio::test]
async fn resources_and_skills_list_and_read() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let resources = mcp(&app, &token, &json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"})).await;
    assert_eq!(resources.status, StatusCode::OK, "{}", resources.body);
    let resources_body = resources.json();
    let listed = resources_body["result"]["resources"].as_array().unwrap();
    assert!(listed.iter().any(|r| r["uri"] == "ui://weft/vercel-savings.html"));
    assert!(listed.iter().any(|r| r["uri"].as_str().unwrap_or_default().starts_with("skill://")));
    let read = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read",
            "params": {"uri": "ui://weft/vps-size.html"}}),
    )
    .await;
    assert_eq!(read.json()["result"]["contents"][0]["mimeType"], "text/html;profile=mcp-app");
    let skills = mcp(&app, &token, &json!({"jsonrpc": "2.0", "id": 3, "method": "skills/list"})).await;
    let skills_body = skills.json();
    assert!(skills_body["result"]["skills"].as_array().unwrap().len() >= 5);
    let skill = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "skills/get",
            "params": {"uri": "skill://deploy-to-weft/SKILL.md"}}),
    )
    .await;
    assert_eq!(skill.json()["result"]["skill"]["frontmatter"]["name"], "deploy-to-weft");
}

#[tokio::test]
async fn destructive_tool_elicits_form_when_client_declares_it() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let _ = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "create_project", "arguments": {"name": "shop", "repo": "acme/shop"}}}),
    )
    .await;
    let asked = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "delete_project",
            "arguments": {"name": "shop"},
            "_meta": meta(&caps_form_url_tasks())
        }
    });
    let elicited = mcp(&app, &token, &asked).await;
    assert_eq!(elicited.status, StatusCode::OK, "{}", elicited.body);
    let result = &elicited.json()["result"];
    assert_eq!(result["resultType"], "input_required");
    assert_eq!(result["inputRequests"]["confirm"]["params"]["mode"], "form");
    let state_token = result["requestState"].as_str().unwrap().to_owned();
    let confirmed = json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {
            "name": "delete_project",
            "arguments": {"name": "shop"},
            "requestState": state_token,
            "inputResponses": {
                "confirm": { "action": "accept", "content": { "confirm": true } }
            },
            "_meta": meta(&caps_form_url_tasks())
        }
    });
    let done = mcp(&app, &token, &confirmed).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    assert_eq!(done.json()["result"]["isError"], false, "{}", done.body);
}

#[tokio::test]
async fn legacy_client_deletes_without_elicitation_meta() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let _ = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "create_project", "arguments": {"name": "shop", "repo": "acme/shop"}}}),
    )
    .await;
    let deleted = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "delete_project", "arguments": {"name": "shop"}}}),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(deleted.json()["result"]["isError"], false, "{}", deleted.body);
}

#[tokio::test]
async fn set_env_elicits_url_mode_when_client_supports_it() {
    let mut state = state();
    state.mcp_url = Some("https://mcp.weft.test".to_owned());
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let _ = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "create_project", "arguments": {"name": "shop", "repo": "acme/shop"}}}),
    )
    .await;
    let asked = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "set_env",
            "arguments": {"name": "shop", "key": "SECRET", "value": "x", "environments": "production"},
            "_meta": meta(&json!({ "elicitation": { "form": {}, "url": {} } }))
        }
    });
    let elicited = mcp(&app, &token, &asked).await;
    let result = &elicited.json()["result"];
    assert_eq!(result["resultType"], "input_required", "{}", elicited.body);
    assert_eq!(result["inputRequests"]["open_url"]["params"]["mode"], "url");
    let url = result["inputRequests"]["open_url"]["params"]["url"].as_str().unwrap();
    assert!(url.contains("https://mcp.weft.test"), "{url}");
}

#[tokio::test]
async fn deploy_with_tasks_capability_returns_task_handle() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let _ = mcp(
        &app,
        &token,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "create_project", "arguments": {"name": "shop", "repo": "acme/shop"}}}),
    )
    .await;
    let deploy = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "deploy",
            "arguments": {"name": "shop", "branch": "main"},
            "_meta": meta(&json!({ "extensions": { "io.modelcontextprotocol/tasks": {} } }))
        }
    });
    let created = mcp(&app, &token, &deploy).await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.body);
    let result = &created.json()["result"];
    assert_eq!(result["resultType"], "task", "{}", created.body);
    let task_id = result["taskId"].as_str().unwrap().to_owned();
    let mut last = Value::Null;
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let got = mcp(
            &app,
            &token,
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tasks/get", "params": {"taskId": task_id}}),
        )
        .await;
        last = got.json()["result"].clone();
        if last["status"] == "completed" || last["status"] == "failed" {
            break;
        }
    }
    assert!(last["status"] == "completed" || last["status"] == "failed", "task never settled: {last}");
}

#[tokio::test]
async fn protocol_header_2026_07_28_is_accepted() {
    let state = state();
    let app = router(state.clone());
    let token = let_in(&state, &app, "octocat").await;
    let bearer = format!("Bearer {token}");
    let answered = send(
        &app,
        Method::POST,
        "/v1/mcp",
        &[("authorization", &bearer), ("mcp-protocol-version", "2026-07-28")],
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string(),
    )
    .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
}
