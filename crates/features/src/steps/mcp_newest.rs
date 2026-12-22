//! `mcp-over-http.feature`: the scenario's MCP client speaking MCP's newest revision (decision 0238), which says in each
//! request what it speaks and what it can do, and puts what the control plane asks before its person.

use cucumber::{then, when};
use serde_json::{Value, json};

use super::mcp_http::{api, client};
use crate::world::Weft;

/// One request of the newest revision, from a client that can put a form before its person: the answer's result.
async fn ask(world: &mut Weft, method: &'static str, params: Value) -> Value {
    let url = format!("{}/v1/mcp", api(world));
    let token = client(world).token.clone().expect("the client has no token");
    let name = params["name"].as_str().or(params["uri"].as_str()).unwrap_or("-").to_owned();
    let mut params = params;
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {"elicitation": {"form": {}}}
    });
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let answered: Value = tokio::task::spawn_blocking(move || {
        let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let request = http
            .post(&url)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", method)
            .header("mcp-name", name);
        let text = request.send(message).unwrap().body_mut().read_to_string().unwrap();
        serde_json::from_str(&text).unwrap()
    })
    .await
    .unwrap();
    assert!(answered["error"].is_null(), "{answered}");
    let result = answered["result"].clone();
    client(world).newest = result.clone();
    result
}

#[when("the MCP client of the newest revision asks what is offered")]
async fn asks_what_is_offered(world: &mut Weft) {
    ask(world, "server/discover", json!({})).await;
}

#[then(expr = "it is told of {string} and {string}")]
fn told_of(world: &mut Weft, newest: String, before: String) {
    let versions = client(world).newest["supportedVersions"].clone();
    let versions = versions.as_array().expect("no versions");
    assert!(versions.contains(&json!(newest)) && versions.contains(&json!(before)), "{versions:?}");
}

#[then(expr = "it reads the page {string} and the skill {string}")]
async fn reads(world: &mut Weft, page: String, skill: String) {
    for (uri, holds) in [(page, "<!DOCTYPE html>"), (skill, "---\nname: ")] {
        let read = ask(world, "resources/read", json!({"uri": uri})).await;
        let text = read["contents"][0]["text"].as_str().expect("no text");
        assert!(text.starts_with(holds), "{uri}: {text}");
    }
}

fn delete(project: &str) -> Value {
    json!({"name": "delete_project", "arguments": {"name": project}})
}

#[when(expr = "the MCP client of the newest revision asks to delete {string}")]
async fn asks_to_delete(world: &mut Weft, project: String) {
    ask(world, "tools/call", delete(&project)).await;
}

#[then(expr = "its person is asked, and told it is {string}")]
fn person_is_asked(world: &mut Weft, project: String) {
    let asked = &client(world).newest;
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    let message = asked["inputRequests"]["confirm"]["params"]["message"].as_str().expect("no message");
    assert!(message.contains("`delete_project`") && message.contains(&format!("\"{project}\"")), "{message}");
}

#[when(regex = r"^the person says (yes|no)$")]
async fn person_says(world: &mut Weft, said: String) {
    let mut params = delete("shop");
    params["requestState"] = client(world).newest["requestState"].clone();
    params["inputResponses"] =
        json!({"confirm": {"action": "accept", "content": {"confirm": said == "yes"}}});
    let answered = ask(world, "tools/call", params).await;
    assert_eq!(
        (&answered["resultType"], &answered["isError"]),
        (&json!("complete"), &json!(false)),
        "{answered}"
    );
}
