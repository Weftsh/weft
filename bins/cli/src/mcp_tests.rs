use serde_json::{Map, Value, json};
use weft_contracts::Operation;

use super::*;

#[test]
fn serves_messages_line_by_line_until_input_ends() {
    let echo = |op: &Operation, _: &Map<String, Value>| Ok(json!({ "operation": op.id }));
    let mut input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n".as_bytes();
    let mut output = Vec::new();
    serve(&mut input, &mut output, &echo).unwrap();
    let lines: Vec<&str> = std::str::from_utf8(&output).unwrap().lines().collect();
    assert_eq!(lines, [r#"{"id":1,"jsonrpc":"2.0","result":{}}"#, r#"{"id":2,"jsonrpc":"2.0","result":{}}"#]);
}

#[test]
fn calls_the_api_for_a_tool_and_answers_on_its_line() {
    let echo = |op: &Operation, args: &Map<String, Value>| Ok(json!({ "operation": op.id, "args": args }));
    let call = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "get_project", "arguments": {"name": "shop"}}});
    let mut input = format!("{call}\n");
    let mut output = Vec::new();
    serve(&mut input.as_bytes(), &mut output, &echo).unwrap();
    input.clear();
    let reply: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(reply["id"], 3);
    assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("projects.get"));
}
