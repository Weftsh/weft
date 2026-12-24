//! `ssh-keys.feature`: Weft giving its own SSH key up once the installed server's agent has called in (decision 0251),
//! by the turn the control plane takes every half minute.

use cucumber::{given, when};
use weft_domain::{ServerId, TeamId};
use weft_ports::ServerStore;

use super::install::calls_in_with;
use crate::world::Weft;

#[given("Weft looked for SSH keys to give up")]
#[when("Weft looks for SSH keys to give up")]
async fn a_turn(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (_stop, stopping) = tokio::sync::watch::channel(false);
    weft_control_plane::ssh_keys_given_up::turn(state, &stopping).await;
}

#[given(
    regex = r"^the agent of the printed install script asked for work as (\S+) with the key it was handed$"
)]
async fn the_scripts_agent_called(world: &mut Weft, server: String) {
    let (_, printed) = world.history.last().expect("no command has run");
    let key = printed.stdout.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN="));
    let key = key.expect("the last command printed no install script").to_owned();
    calls_in_with(world, key, &server).await;
}

#[given(regex = r"^an install on the server at (\S+) ends within Weft's wait again$")]
fn in_time_again(world: &mut Weft, host: String) {
    world.ssh.as_ref().unwrap().in_time(&host);
}

#[given(regex = r"^the owner of the server at (\S+) added Weft's new key for (srv_\S+)$")]
async fn owner_added(world: &mut Weft, host: String, server: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = ServerId::parse(&server).unwrap();
    let connection = state.servers.connection(&TeamId::first(), &id).await.unwrap().expect("no such server");
    let key = connection.key.expect("Weft holds no key").public_key;
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", &key);
}
