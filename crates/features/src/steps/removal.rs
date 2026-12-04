//! `remove-server.feature`: `weft servers remove` against the real control plane, with the server in memory.

use cucumber::{given, then};

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given(expr = "{word}'s agent has called in with {int} MB")]
async fn agent_called_in(world: &mut Weft, server: String, memory_mb: u64) {
    world.other_servers.push((server.clone(), memory_mb));
    let claimed = super::placement::ask_for_work(world, &server).await;
    assert_eq!(claimed.job, None, "it calls in before there is anything for it");
}

/// How often `host` was told to take Weft off itself.
fn uninstalls(world: &Weft, host: &str) -> usize {
    let ran = world.ssh.as_ref().expect("the control plane is not running").ran();
    ran.iter()
        .filter(|r| r.host == host && r.command == weft_application::server_removal::UNINSTALL_COMMAND)
        .count()
}

#[then(regex = r"^the server at (\S+) ran weft-uninstall as root, once$")]
fn ran_uninstall(world: &mut Weft, host: String) {
    assert_eq!(uninstalls(world, &host), 1);
}

#[then(regex = r"^the server at (\S+) never ran weft-uninstall$")]
fn never_ran_uninstall(world: &mut Weft, host: String) {
    assert_eq!(uninstalls(world, &host), 0);
}

#[then(regex = r#"^`weft servers list` shows (srv_\S+) as "([^"]+)"$"#)]
async fn listed_as(world: &mut Weft, server: String, status: String) {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    let line =
        outcome.stdout.lines().find(|line| line.starts_with(&format!("{server} "))).expect(&outcome.stdout);
    assert!(line.split("  ").any(|cell| cell.trim() == status), "{line}");
}

/// Weft forgot the key it made for the server: nothing can be sent there in its name, the install script included.
#[then(expr = "Weft keeps no key for {word}")]
async fn keeps_no_key(world: &mut Weft, server: String) {
    let outcome = weft(world, &format!("weft servers install-script {server}"), TOKEN).await;
    assert_eq!(outcome.code, 5, "{outcome:?}");
}
