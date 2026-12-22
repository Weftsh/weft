//! `mcp-read-only.feature`: Claude on the web, signing in to the real control plane at the address it is known by, with
//! the scenario's browser standing in for the person and pressing what the page itself offers (decision 0241).

use cucumber::{then, when};
use serde_json::{Value, json};
use weft_contracts::{Method, OPERATIONS, read_only};

use super::mcp_http::{api, client, mcp, send, sign_in_at};
use super::projects::weft;
use crate::browser::{Browser, Lets};
use crate::world::{TOKEN, Weft};

const CLAUDE: &str = "https://claude.ai/api/mcp/auth_callback";

async fn lets_in(world: &mut Weft, login: String, lets: Lets) {
    sign_in_at(world, login, Browser::new().letting(lets), CLAUDE).await;
}

#[when(regex = r"^(\S+) lets Claude in from claude\.ai as the page offers it$")]
async fn as_offered(world: &mut Weft, login: String) {
    lets_in(world, login, Lets::AsOffered).await;
}

#[when(regex = r#"^(\S+) lets Claude in from claude\.ai to read "([^"]+)" alone$"#)]
async fn to_read_one(world: &mut Weft, login: String, project: String) {
    lets_in(world, login, Lets::Read(vec![project])).await;
}

#[when(regex = r"^(\S+) lets Claude in from claude\.ai to do everything they can$")]
async fn to_do_everything(world: &mut Weft, login: String) {
    lets_in(world, login, Lets::Everything).await;
}

#[then(expr = "the page said {string} asks, and offered reading alone first")]
fn page_said(world: &mut Weft, site: String) {
    let asked = client(world).asked_on.clone().expect("nobody was asked");
    assert!(asked.contains(&format!("<strong>{site}</strong> asks")), "{asked}");
    let chosen: Vec<_> = asked.split("<input ").filter(|input| input.contains(" checked")).collect();
    assert!(chosen.len() == 1 && chosen[0].contains("value=\"read\""), "{chosen:?}");
}

/// Calls `tool` as Claude: whether it failed, and what it said.
async fn call(world: &mut Weft, tool: &str, arguments: Value) -> (bool, String) {
    let token = client(world).token.clone().expect("Claude has no token");
    let asked = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
    let (status, _, body) = mcp(world, Some(token), &asked).await;
    assert_eq!(status, 200, "{body}");
    let result = &body["result"];
    let said = result["content"][0]["text"].as_str().map_or_else(|| body["error"].to_string(), str::to_owned);
    (result["isError"] != json!(false), said)
}

#[then(expr = "Claude lists the projects {string}")]
async fn lists_projects(world: &mut Weft, names: String) {
    let (failed, said) = call(world, "list_projects", json!({})).await;
    assert!(!failed, "{said}");
    let listed: Value = serde_json::from_str(&said).unwrap();
    let mut listed: Vec<_> = listed.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    listed.sort_unstable();
    assert_eq!(listed.join(", "), names);
}

#[then(expr = "Claude reads {string} in the log of the latest deployment of {string}")]
async fn reads_the_log(world: &mut Weft, text: String, project: String) {
    let (failed, said) = call(world, "list_deployments", json!({"name": project})).await;
    assert!(!failed, "{said}");
    let listed: Value = serde_json::from_str(&said).unwrap();
    let (failed, log) = call(world, "get_build_log", json!({"name": project, "id": listed[0]["id"]})).await;
    assert!(!failed && log.contains(&text), "{log}");
}

#[then(expr = "Claude is refused the logs of {string}")]
async fn refused_the_logs(world: &mut Weft, project: String) {
    let (failed, said) = call(world, "get_logs", json!({"name": project})).await;
    assert!(failed && said.contains(read_only::NOT_CHOSEN), "{said}");
}

async fn offered(world: &mut Weft) -> Vec<Value> {
    let token = client(world).token.clone();
    let listed = mcp(world, token, &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"})).await.2;
    listed["result"]["tools"].as_array().unwrap().clone()
}

#[then("Claude is offered tools that read and none that change anything")]
async fn offered_reads(world: &mut Weft) {
    let tools = offered(world).await;
    assert!(tools.len() >= 8, "{tools:?}");
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(true), "{tool}");
    }
}

/// Every one there is, not only those a person would think of.
#[then("Claude is refused every tool it was not offered")]
async fn refused_the_rest(world: &mut Weft) {
    let offered: Vec<_> = offered(world).await.iter().map(|tool| tool["name"].clone()).collect();
    for op in OPERATIONS.iter().filter(|op| !offered.contains(&json!(op.mcp_tool))) {
        let given = op.inputs.iter().map(|input| (input.name.to_owned(), json!("shop"))).collect();
        let (failed, said) = call(world, op.mcp_tool, Value::Object(given)).await;
        assert!(failed && said.contains(read_only::ONLY_READS), "{}: {said}", op.mcp_tool);
    }
}

#[then("Claude is refused the API's own routes for them")]
async fn refused_by_the_api(world: &mut Weft) {
    let token = client(world).token.clone();
    for op in OPERATIONS.iter().filter(|op| !read_only::reads(op) && op.method == Method::Post) {
        let url = format!("{}{}", api(world), op.path.replace("{name}", "shop").replace(['{', '}'], ""));
        let (status, _, body) = send(url, "application/json", "{}".to_owned(), token.clone()).await;
        // Some are nobody's but the operator's, and say so.
        assert_eq!((status, &body["code"]), (403, &json!("forbidden")), "{}: {body}", op.id);
    }
}

#[when("I revoke Claude's token")]
async fn revoke(world: &mut Weft) {
    let listed = weft(world, "weft tokens list --json", TOKEN).await;
    let tokens: Value = serde_json::from_str(&listed.stdout).unwrap();
    let id = tokens.as_array().unwrap().iter().find(|t| t["client"] == "Claude").unwrap()["id"].clone();
    let revoked = weft(world, &format!("weft tokens revoke {}", id.as_str().unwrap()), TOKEN).await;
    assert_eq!(revoked.code, 0, "{revoked:?}");
}
