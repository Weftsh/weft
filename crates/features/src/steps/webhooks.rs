//! `weft webhooks` (decision 0209): a subscription named from the command, then a test delivery and its list.

use cucumber::when;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[when("I test the webhook just created")]
async fn test_created(world: &mut Weft) {
    let id = webhook_id(world);
    ran(world, &format!("weft webhooks test {id}")).await;
}

#[when("I list deliveries for the webhook just created")]
async fn deliveries_created(world: &mut Weft) {
    let id = webhook_id(world);
    ran(world, &format!("weft webhooks deliveries {id}")).await;
}

async fn ran(world: &mut Weft, command: &str) {
    let outcome = weft(world, command, TOKEN).await;
    world.history.push((command.to_owned(), outcome.clone()));
    world.last = Some(outcome);
}

fn webhook_id(world: &Weft) -> String {
    let found = world.history.iter().rev().find_map(|(_, outcome)| id_in(&outcome.stdout));
    found.unwrap_or_else(|| {
        panic!("no webhook id in {:?}", world.history.iter().map(|(_, o)| &o.stdout).collect::<Vec<_>>())
    })
}

fn id_in(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let id = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
        id.starts_with("whook_").then(|| id.to_owned())
    })
}
