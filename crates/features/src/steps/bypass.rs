//! `bypass.feature`: tokens made with the CLI, sent by an agent in a header, checked by the router.

use cucumber::{then, when};
use weft_ports::BypassStore;

use super::builds::{through_the_router, through_the_router_with};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// What the last `weft bypass create` printed: the token on its first line, and its id.
pub(super) fn created(world: &Weft) -> (String, String) {
    let (_, outcome) = world
        .history
        .iter()
        .rev()
        .find(|(command, _)| command.starts_with("weft bypass create"))
        .expect("no bypass token was made in this scenario");
    let token = outcome.stdout.lines().next().unwrap_or_default().trim().to_owned();
    let id = outcome
        .stdout
        .lines()
        .find_map(|l| l.trim().strip_prefix("id"))
        .unwrap_or_default()
        .trim()
        .to_owned();
    (token, id)
}

#[when(expr = "an agent opens {string} with the bypass token")]
async fn an_agent_opens(world: &mut Weft, url: String) {
    let (token, _) = created(world);
    world.answer = Some(through_the_router_with(world, &url, &[("x-weft-protection-bypass", &token)]).await);
}

#[then(expr = "it gets {string}")]
fn it_gets(world: &mut Weft, body: String) {
    assert_eq!(world.answer.clone(), Some((200, body)));
}

#[then("it is asked to sign in")]
fn it_is_asked_to_sign_in(world: &mut Weft) {
    let (status, body) = world.answer.clone().expect("nothing was opened");
    assert_eq!(status, 401, "{body}");
}

#[then(expr = "someone without the token opening {string} is asked to sign in")]
async fn someone_without_the_token(world: &mut Weft, url: String) {
    assert_eq!(through_the_router(world, &url).await.0, 401);
}

#[when("I revoke that bypass token")]
async fn i_revoke_it(world: &mut Weft) {
    let (_, id) = created(world);
    let outcome = weft(world, &format!("weft bypass revoke shop {id}"), TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

#[then("the token it printed is not stored anywhere in the control plane")]
async fn the_token_is_not_stored(world: &mut Weft) {
    let token = world.last().stdout.lines().next().unwrap_or_default().trim().to_owned();
    assert!(token.starts_with("wbt_"), "{token}");
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let kept = state.bypass_tokens.all().await.unwrap();
    assert_eq!(kept.len(), 1);
    assert!(kept.iter().all(|(_, t)| !t.digest.contains(&token) && !t.id.contains(&token)));
}
