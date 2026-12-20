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
            && boot.contains("systemctl restart weft-firewall weft-runtime weft-agent weft-edge.path\n")
            && boot.contains("|| systemctl restart weft-router\n")
    );
}

/// What a cloud keeps in a server's user data, which anything on the server can read (decision 0180), holds a key that
/// works only until the agent has its own.
#[then("the key in the new server's first boot is an install key, never the server's own")]
fn first_boot_key(world: &mut Weft) {
    let boot = first_boot(world);
    let key = boot
        .lines()
        .find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN="))
        .expect("no key in the first boot");
    assert!(weft_domain::ServerKey::read(key).is_none(), "the server's own key is in its user data");
    let (install, _) = weft_domain::InstallKey::read(key).expect("an install key");
    assert_eq!(install.server.as_str(), created(world));
}

/// The script the new server runs on its first boot.
fn first_boot(world: &Weft) -> String {
    let name = format!("weft-{}", created(world).replace('_', "-"));
    world.cloud.as_ref().unwrap().user_data(&name).expect("the cloud has no such server")
}

#[then("the new server's first boot lets nothing reach it but SSH and its router")]
fn lets_in_ssh_and_the_router(world: &mut Weft) {
    let boot = first_boot(world);
    let rules = weft_domain::lockdown_rules(weft_domain::LOCKDOWN_TABLE, "$http_port", "$https_port");
    assert!(boot.contains(&format!("cat >> /etc/weft/firewall.nft <<WEFT_LOCKDOWN\n{rules}WEFT_LOCKDOWN\n")));
    // Written before the unit that loads the firewall at every boot is started.
    assert!(boot.find("WEFT_LOCKDOWN") < boot.find("systemctl restart weft-firewall"));
}

#[then("it signs in over SSH by key alone, and takes its security updates by itself")]
fn by_key_with_updates(world: &mut Weft) {
    let boot = first_boot(world);
    assert!(boot.contains(&format!("<<'WEFT_SSH'\n{}WEFT_SSH\n", weft_domain::SSH_BY_KEY)));
    assert!(boot.contains(&format!("<<'WEFT_APT'\n{}WEFT_APT\n", weft_domain::SECURITY_UPDATES)));
    assert!(boot.contains("archive_packages unattended-upgrades\n"));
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

#[given(regex = r#"^I ran `(weft clouds sizes-for (\S+) [^`]*)` with the \S+ token "([^"]+)"$"#)]
#[when(regex = r#"^I run `(weft clouds sizes-for (\S+) [^`]*)` with the \S+ token "([^"]+)"$"#)]
async fn sizes_with_token(world: &mut Weft, command: String, provider: String, token: String) {
    connect_with_token(world, command, provider, token).await;
}

/// The size the provider was asked to make the scenario's newest server of.
#[then(regex = r#"^the new server was made of the size "([^"]+)"$"#)]
fn new_server_size(world: &mut Weft, size: String) {
    let name = format!("weft-{}", created(world).replace('_', "-"));
    let made = world.cloud.as_ref().unwrap().size_made(&name);
    assert_eq!(made.as_deref(), Some(size.as_str()));
}

/// The size the first server the scenario made was made of.
#[then(regex = r#"^the server made before was made of the size "([^"]+)"$"#)]
fn earlier_server_size(world: &mut Weft, size: String) {
    let id = world
        .history
        .iter()
        .filter(|(command, outcome)| command.starts_with("weft servers create") && outcome.code == 0)
        .find_map(|(_, outcome)| outcome.stdout.split_whitespace().nth(1).map(str::to_owned))
        .expect("no server was created");
    let name = format!("weft-{}", id.replace('_', "-"));
    let made = world.cloud.as_ref().unwrap().size_made(&name);
    assert_eq!(made.as_deref(), Some(size.as_str()));
}
