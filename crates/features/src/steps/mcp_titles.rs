//! `mcp-over-http.feature`: what a person reads in place of a tool's name, on each list a client is given.

use std::collections::BTreeSet;

use cucumber::{then, when};
use serde_json::json;

use super::mcp_http::{client, mcp};
use crate::world::Weft;

#[when("the MCP client lists its tools")]
async fn lists_its_tools(world: &mut Weft) {
    let token = client(world).token.clone().expect("the client has no token");
    let answered = mcp(world, Some(token), &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    client(world).answered = Some(answered);
}

#[then("every tool it lists has a title of its own")]
fn every_tool_has_a_title(world: &mut Weft) {
    let (status, _, body) = client(world).answered.clone().expect("no tools were listed");
    assert_eq!(status, 200, "{body}");
    let tools = body["result"]["tools"].as_array().expect("tools array");
    assert!(!tools.is_empty(), "{body}");
    let mut titles = BTreeSet::new();
    for tool in tools {
        let title = tool["title"].as_str().unwrap_or_default();
        assert!(!title.is_empty() && titles.insert(title), "no title of its own: {tool}");
        assert_eq!(tool["annotations"]["title"], title, "{tool}");
    }
}
