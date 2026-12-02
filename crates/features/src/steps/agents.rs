//! `agents.feature`: `weft mcp` against the scenario's control plane, fed messages as an agent would send them.

use cucumber::gherkin::Step;
use cucumber::{then, when};
use serde_json::Value;
use weft_contracts::OPERATIONS;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[when("an agent sends these messages to `weft mcp`")]
async fn an_agent_sends(world: &mut Weft, step: &Step) {
    let messages = step.docstring.clone().expect("the messages, one per line");
    let api = world.api.clone();
    let output = tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = move |key: &str| match key {
            "WEFT_API_URL" => api.clone(),
            "WEFT_TOKEN" => Some(TOKEN.to_owned()),
            _ => None,
        };
        let code = weft_cli::run(
            ["weft".to_owned(), "mcp".to_owned()],
            env,
            &mut messages.as_bytes(),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
        String::from_utf8(out).unwrap()
    })
    .await
    .unwrap();
    world.answers = output.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
}

#[then("every answer succeeded")]
fn every_answer_succeeded(world: &mut Weft) {
    assert!(!world.answers.is_empty());
    for answer in &world.answers {
        assert!(answer.get("error").is_none() && answer["result"]["isError"] != true, "{answer}");
    }
}

#[then("the tools listed are every operation in the contract")]
fn the_tools_are_every_operation(world: &mut Weft) {
    let listing =
        world.answers.iter().find(|a| a["result"]["tools"].is_array()).expect("no tools/list answer");
    let mut tools: Vec<&str> =
        listing["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    let mut expected: Vec<&str> = OPERATIONS.iter().map(|op| op.mcp_tool).collect();
    tools.sort_unstable();
    expected.sort_unstable();
    assert_eq!(tools, expected);
}

#[then(expr = "`weft deployments list shop` lists {string}")]
async fn the_list_lists(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    assert!(outcome.stdout.contains(&text), "{}", outcome.stdout);
}

#[then(expr = "the answer is a tool error saying {string}")]
fn a_tool_error(world: &mut Weft, text: String) {
    let answer: &Value = world.answers.first().expect("no answer");
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert_eq!(answer["result"]["content"][0]["text"], text.as_str());
}
