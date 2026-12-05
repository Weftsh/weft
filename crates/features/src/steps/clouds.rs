//! `clouds.feature`: cloud accounts and the servers Weft creates in them, with the cloud in memory.

use cucumber::{given, then, when};

use super::projects::{weft, weft_with};
use crate::world::{TOKEN, Weft};

#[given(regex = r#"^I ran `(weft clouds connect (\S+) [^`]*)` with the \S+ token "([^"]+)"$"#)]
#[when(regex = r#"^I run `(weft clouds connect (\S+) [^`]*)` with the \S+ token "([^"]+)"$"#)]
async fn connect_with_token(world: &mut Weft, command: String, provider: String, token: String) {
    let variable = weft_contracts::token_variable(&provider).expect("a cloud Weft creates servers in");
    let outcome = weft_with(world, &command, TOKEN, &[(variable, &token)]).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

/// The server the scenario's last `weft servers create` made, or the autoscaler did: its id.
pub(super) fn created(world: &Weft) -> String {
    if let Some(id) = &world.made_by_autoscaler {
        return id.clone();
    }
    world
        .history
        .iter()
        .rev()
        .filter(|(command, outcome)| command.starts_with("weft servers create") && outcome.code == 0)
        .find_map(|(_, outcome)| outcome.stdout.split_whitespace().nth(1).map(str::to_owned))
        .expect("no server was created")
}

#[then("the new server's first boot installs Weft for it")]
fn first_boot_installs(world: &mut Weft) {
    let id = created(world);
    let name = format!("weft-{}", id.replace('_', "-"));
    let boot = world.cloud.as_ref().unwrap().user_data(&name).expect("the cloud has no such server");
    assert!(boot.starts_with("#!/bin/bash"), "{boot}");
    assert!(
        boot.contains(&format!("WEFT_SERVER_ID={id}\n"))
            && boot.contains("systemctl restart weft-firewall weft-agent weft-router")
    );
}

#[then(expr = "`weft servers list` shows the new server as {string}")]
async fn listed_as(world: &mut Weft, status: String) {
    let id = created(world);
    let listed = weft(world, "weft servers list", TOKEN).await;
    let line = listed.stdout.lines().find(|line| line.starts_with(&id)).unwrap_or_default().to_owned();
    assert!(line.contains(&status), "{}", listed.stdout);
}

#[when("I destroy the server Weft made")]
async fn destroy_it(world: &mut Weft) {
    let command = format!("weft servers destroy {}", created(world));
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[given("the cloud does not say what its servers cost")]
fn the_cloud_names_no_price(world: &mut Weft) {
    world.cloud.as_ref().expect("no cloud in this scenario").set_price(None);
}

#[given("the cloud will make the next server but lose its answer")]
fn the_cloud_loses_the_next_answer(world: &mut Weft) {
    world.cloud.as_ref().expect("no cloud in this scenario").lose_next_answer();
}

#[then(regex = r"^the cloud holds (\d+) servers? of Weft's$")]
async fn the_cloud_holds(world: &mut Weft, count: usize) {
    use weft_ports::ComputeProvider;
    let cloud = world.cloud.clone().unwrap();
    assert_eq!(cloud.list("provider-token", "weft").await.unwrap().len(), count);
}

#[then("the cloud holds no servers of Weft's")]
async fn none_left(world: &mut Weft) {
    use weft_ports::ComputeProvider;
    let cloud = world.cloud.clone().unwrap();
    assert!(cloud.list("provider-token", "weft").await.unwrap().is_empty());
}
