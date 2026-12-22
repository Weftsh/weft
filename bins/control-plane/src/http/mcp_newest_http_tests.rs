//! What a client of MCP's newest revision, 2026-07-28, is answered over HTTP (decision 0238), and that a client of
//! before is answered as it always was.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;

use crate::http::oauth::tests::{Answer, send};
use crate::http::router;
use crate::http::tests::{State, TOKEN, authed, state};

pub(in crate::http) const AUTH: &str = "/v1/mcp";
const KEYLESS: &str = "/v1/mcp/keyless";

/// A client that can put a form and a page before its person, and knows tasks.
pub(in crate::http) fn able() -> Value {
    json!({"elicitation": {"form": {}, "url": {}}, "extensions": {"io.modelcontextprotocol/tasks": {}}})
}

/// A request of the newest revision, its headers saying what its body does.
pub(in crate::http) async fn newest(
    app: &Router,
    path: &str,
    token: Option<&str>,
    method: &str,
    params: Value,
    able: &Value,
) -> Answer {
    let name =
        ["name", "uri", "taskId"].iter().find_map(|field| params[*field].as_str()).unwrap_or("-").to_owned();
    let mut params = params;
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": able
    });
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let bearer = format!("Bearer {}", token.unwrap_or_default());
    let mut headers =
        vec![("mcp-protocol-version", "2026-07-28"), ("mcp-method", method), ("mcp-name", name.as_str())];
    headers.extend(token.map(|_| ("authorization", bearer.as_str())));
    send(app, Method::POST, path, &headers, &message).await
}

/// A control plane on a clock the test moves, with the project `shop`.
pub(in crate::http) async fn shop() -> (Router, State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = router(state.clone());
    let made =
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    assert_eq!(made.0, StatusCode::CREATED, "{}", made.1);
    (app, state, clock)
}

#[tokio::test]
async fn a_client_of_the_newest_finds_out_lists_reads_and_calls_with_no_handshake() {
    let (app, _, _) = shop().await;
    for (path, token) in [(AUTH, Some(TOKEN)), (KEYLESS, None)] {
        let said = newest(&app, path, token, "server/discover", json!({}), &json!({})).await;
        assert_eq!(said.status, StatusCode::OK, "{}", said.body);
        assert_eq!(said.json()["result"]["supportedVersions"][0], "2026-07-28");
        let resources = newest(&app, path, token, "resources/list", json!({}), &json!({})).await.json();
        let uri = resources["result"]["resources"][0]["uri"].clone();
        let read = newest(&app, path, token, "resources/read", json!({"uri": uri}), &json!({})).await.json();
        assert_eq!(read["result"]["contents"][0]["uri"], uri, "{path}");
    }
    let listed =
        newest(&app, AUTH, Some(TOKEN), "tools/call", json!({"name": "list_projects"}), &json!({})).await;
    let result = listed.json()["result"].clone();
    assert_eq!((&result["resultType"], &result["isError"]), (&json!("complete"), &json!(false)), "{result}");
    assert!(result["content"][0]["text"].as_str().unwrap().contains("acme/shop"));
    let savings =
        json!({"name": "vercel_savings", "arguments": {"team_seats": 2, "monthly_bandwidth_gb": 100}});
    let saved = newest(&app, KEYLESS, None, "tools/call", savings, &json!({})).await.json();
    assert_eq!(
        (&saved["result"]["resultType"], &saved["result"]["isError"]),
        (&json!("complete"), &json!(false))
    );
}

/// The status goes with the refusal, as a proxy in between and a client's own library read it.
#[tokio::test]
async fn a_request_that_is_not_right_is_refused_with_the_status_that_says_so() {
    let (app, _, _) = shop().await;
    let none = json!({});
    let gone = newest(&app, AUTH, Some(TOKEN), "ping", json!({}), &none).await;
    assert_eq!((gone.status, &gone.json()["error"]["code"]), (StatusCode::NOT_FOUND, &json!(-32601)));
    let tasks = newest(&app, AUTH, Some(TOKEN), "tasks/get", json!({"taskId": "t"}), &none).await;
    assert_eq!((tasks.status, &tasks.json()["error"]["code"]), (StatusCode::BAD_REQUEST, &json!(-32021)));
    // The headers name one tool and the body calls another.
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "delete_project", "arguments": {"name": "shop"},
        "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}}}});
    let bearer = format!("Bearer {TOKEN}");
    let headers = [
        ("authorization", bearer.as_str()),
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", "tools/call"),
        ("mcp-name", "list_projects"),
    ];
    let mixed = send(&app, Method::POST, AUTH, &headers, &body.to_string()).await;
    assert_eq!((mixed.status, &mixed.json()["error"]["code"]), (StatusCode::BAD_REQUEST, &json!(-32020)));
    assert_eq!(
        authed(&app, Method::GET, "/v1/projects/shop", None).await.0,
        StatusCode::OK,
        "nothing was done"
    );
}

/// A version nobody serves is answered in the words of whoever asks: the newest's own, or those of before.
#[tokio::test]
async fn a_version_nobody_serves_is_refused_to_each_in_its_own_words() {
    let (app, _, _) = shop().await;
    let bearer = format!("Bearer {TOKEN}");
    for path in [AUTH, KEYLESS] {
        let headers = [("authorization", bearer.as_str()), ("mcp-protocol-version", "2027-01-01")];
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let before = send(&app, Method::POST, path, &headers, &hello.to_string()).await;
        assert_eq!(before.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            before.json()["message"],
            "this control plane speaks MCP 2025-03-26, 2025-06-18, 2025-11-25"
        );
        let garbage = send(&app, Method::POST, path, &headers, "{not json").await;
        assert_eq!(garbage.json(), before.json());
        let huge = send(&app, Method::POST, path, &headers, &"x".repeat(600 * 1024)).await;
        assert_eq!((huge.status, huge.json()), (StatusCode::BAD_REQUEST, before.json()));
        let mut newer = hello.clone();
        newer["params"] = json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2027-01-01"}});
        let refused = send(&app, Method::POST, path, &headers, &newer.to_string()).await;
        assert_eq!(
            (refused.status, &refused.json()["error"]["code"]),
            (StatusCode::BAD_REQUEST, &json!(-32022))
        );
    }
}

/// Everything that holds a client of before holds one of the newest: who may ask, what a page of another site may, how
/// much is read and how often.
#[tokio::test]
async fn the_newest_is_held_to_every_limit_the_others_are() {
    let (app, _, _) = shop().await;
    let none = json!({});
    let nobody = newest(&app, AUTH, None, "server/discover", json!({}), &none).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    let forged = newest(&app, AUTH, Some("wbt_nobody"), "server/discover", json!({}), &none).await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
    let sign_in = newest(&app, KEYLESS, None, "tools/call", json!({"name": "delete_project"}), &able()).await;
    assert_eq!(sign_in.status, StatusCode::UNAUTHORIZED);
    let more = json!({"name": "vercel_json_check", "arguments": {"vercel_json": "x".repeat(200 * 1024)}});
    let large = newest(&app, KEYLESS, None, "tools/call", more, &none).await;
    assert_eq!(large.status, StatusCode::PAYLOAD_TOO_LARGE);
    let mut last = StatusCode::OK;
    for _ in 0..301 {
        last = newest(&app, KEYLESS, None, "server/discover", json!({}), &none).await.status;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

/// A client of before that also says it can ask its person, as revisions before the newest had it say in `initialize`, is
/// asked nothing and has its call made: what it was answered yesterday it is answered today.
#[tokio::test]
async fn a_client_of_before_is_asked_nothing_and_told_nothing_new() {
    let (app, _, _) = shop().await;
    let bearer = format!("Bearer {TOKEN}");
    for version in [None, Some("2025-03-26"), Some("2025-06-18"), Some("2025-11-25")] {
        let mut headers = vec![("authorization", bearer.as_str())];
        headers.extend(version.map(|version| ("mcp-protocol-version", version)));
        let say = async |message: Value| send(&app, Method::POST, AUTH, &headers, &message.to_string()).await;
        for method in ["resources/list", "skills/list", "tasks/get", "server/other"] {
            let answered = say(json!({"jsonrpc": "2.0", "id": 1, "method": method})).await;
            assert_eq!(answered.status, StatusCode::OK);
            let expected = json!({"jsonrpc": "2.0", "id": 1,
                "error": {"code": -32601, "message": format!("method not found: {method}")}});
            assert_eq!(answered.json(), expected);
        }
        let listed = say(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await;
        assert!(!listed.body.contains("_meta") && !listed.body.contains("resultType"));
        let set = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "set_env", "arguments": {"name": "shop", "key": "A", "value": "b"},
            "_meta": {"io.modelcontextprotocol/clientCapabilities": able()}}});
        let answered = say(set).await.json();
        let result = answered["result"].as_object().unwrap();
        assert_eq!(result.keys().collect::<Vec<_>>(), ["content", "isError"], "{version:?}");
        assert_eq!(result["isError"], false, "it was done: {answered}");
    }
}
