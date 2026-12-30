//! What a server with an old agent is refused with, by how Weft reaches it: over SSH, or not at all where Weft made it in
//! a cloud account (decision 0021) or a person started its agent by hand: neither has a connection to rotate a key of or to
//! install over.

use weft_domain::{ServerConnection, SshTarget};

use super::*;

/// `id` is one the team connected over SSH.
pub(super) fn over_ssh(world: &World, id: &str) {
    let connection = ServerConnection {
        id: server(id),
        team: ours(),
        target: SshTarget::parse("203.0.113.10", None, None).unwrap(),
        key: None,
        host_key: None,
        keep_key: false,
        key_mark: 0,
        created_at: world.clock.now(),
    };
    block_on(world.servers.connect(connection, None)).unwrap().unwrap();
}

/// `id`'s agent, of the release `version`, calls and says it runs no services.
fn old(world: &World, id: &str, version: &str) {
    calls(world, id, 1024, |says| {
        (says.runs_services, says.agent_version) = (false, version.to_owned());
    });
}

fn is_old(id: &str, version: &str) -> String {
    format!("{id} says it runs no services, as an agent of an older release does (its agent is {version})")
}

fn made_advice(on: &str) -> String {
    format!(
        "`weft servers create <provider>` makes a new server with the newest agent, then `weft servers drain {on}` and \
         `weft servers destroy {on}` remove the old one; if you started its agent by hand, start the newest agent there \
         instead"
    )
}

fn ssh_advice(on: &str) -> String {
    format!(
        "`weft servers rotate-key {on}` makes an SSH key to add there if Weft holds none, then `weft servers install \
         {on}` puts the newest agent there, and if it still runs no services, `journalctl -u weft-agent` there says why"
    )
}

#[test]
fn an_old_agent_on_a_server_weft_made_is_told_to_make_another_and_remove_it() {
    let world = World::new();
    old(&world, "srv_made", "0.4.0");
    let (is, advice) = (is_old("srv_made", "0.4.0"), made_advice("srv_made"));
    assert_eq!(
        refused(&world, 512, Some("srv_made")),
        format!("{is}: {advice}. Or name another server, or none for the one with the most room")
    );
    assert_eq!(
        refused(&world, 512, None),
        format!(
            "no server of the team's can take it. {is}: {advice}. Or connect another with `weft servers connect <host>`"
        )
    );
}

/// The agents' versions take turns between the two kinds, so sorted by version alone the kinds would too.
#[test]
fn with_old_agents_on_both_kinds_of_server_each_kind_gets_its_own_advice_once() {
    let world = World::new();
    for (id, version) in [("srv_ssh_a", "0.1.0"), ("srv_ssh_b", "0.3.0")] {
        over_ssh(&world, id);
        old(&world, id, version);
    }
    old(&world, "srv_made_a", "0.2.0");
    let refusal = |made: &str| {
        let ssh = [is_old("srv_ssh_a", "0.1.0"), is_old("srv_ssh_b", "0.3.0")].join(", ");
        format!(
            "no server of the team's can take it. {ssh}: {}; {made}. Or connect another with `weft servers connect \
             <host>`",
            ssh_advice("<server>")
        )
    };
    let one = format!("{}: {}", is_old("srv_made_a", "0.2.0"), made_advice("srv_made_a"));
    assert_eq!(refused(&world, 512, None), refusal(&one), "the id where there is one of its kind");
    old(&world, "srv_made_b", "0.4.0");
    let both = [is_old("srv_made_a", "0.2.0"), is_old("srv_made_b", "0.4.0")].join(", ");
    assert_eq!(refused(&world, 512, None), refusal(&format!("{both}: {}", made_advice("<server>"))));
}

#[test]
fn no_advice_is_guessed_where_the_connections_cannot_be_read() {
    let world = World::new();
    old(&world, "srv_made", "0.4.0");
    world.servers.fail_connections(&ours(), true);
    for on in [None, Some("srv_made")] {
        let why = provision(&world, 512, "db", on).unwrap_err();
        assert!(matches!(why, MarketplaceError::Unavailable(_)), "{why:?}");
    }
    world.servers.fail_connections(&ours(), false);
    assert!(refused(&world, 512, None).contains("weft servers create"), "read again, it is told");
}
