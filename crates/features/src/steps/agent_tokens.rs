//! `agent-tokens.feature`: a token made for an agent with the real CLI, then the agent's own commands sent
//! with it, as an agent would run them.

use cucumber::{given, then, when};
use weft_contracts::TokenCreated;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given(regex = r#"^I made an agent token "(\S+)" with `(.+)`$"#)]
async fn i_made_an_agent_token(world: &mut Weft, name: String, command: String) {
    let outcome = weft(world, &format!("{command} --json"), TOKEN).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
    let created: TokenCreated = serde_json::from_str(&outcome.stdout).unwrap();
    assert_eq!(created.view.name.as_deref(), Some(name.as_str()));
    world.agent_token = Some((created.view.id, created.token));
}

#[when(regex = r"^the agent runs `(.+)`$")]
async fn the_agent_runs(world: &mut Weft, command: String) {
    let token = agent_token(world);
    world.last = Some(weft(world, &command, &token).await);
}

#[given(regex = r"^the agent ran `(.+)`$")]
async fn the_agent_ran(world: &mut Weft, command: String) {
    let token = agent_token(world);
    let outcome = weft(world, &command, &token).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
}

#[then("it does not print the agent's token")]
fn it_does_not_print_the_agents_token(world: &mut Weft) {
    let token = agent_token(world);
    assert!(!world.last().stdout.contains(&token), "the token is shown again");
}

#[when("I revoke the agent's token")]
async fn i_revoke_the_agents_token(world: &mut Weft) {
    let (id, _) = world.agent_token.clone().expect("no agent token was made");
    let outcome = weft(world, &format!("weft tokens revoke {id}"), TOKEN).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
}

fn agent_token(world: &Weft) -> String {
    world.agent_token.as_ref().map(|(_, token)| token.clone()).expect("no agent token was made")
}

#[then("it prints what the command before it printed")]
fn it_prints_what_the_command_before_printed(world: &mut Weft) {
    let [.., (before, earlier), (_, last)] = world.history.as_slice() else {
        panic!("fewer than two commands ran")
    };
    assert_eq!(last.stdout, earlier.stdout, "`{before}` answered differently the second time");
}

#[then(regex = r"^`weft tokens list` lists (\d+) tokens?$")]
async fn the_token_list_has(world: &mut Weft, count: usize) {
    let outcome = weft(world, "weft tokens list --json", TOKEN).await;
    let tokens: Vec<serde_json::Value> = serde_json::from_str(&outcome.stdout).unwrap();
    assert_eq!(tokens.len(), count, "{tokens:?}");
}
