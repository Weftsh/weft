//! `connect.feature`: `weft servers connect` against the real control plane.

use cucumber::then;

use crate::world::Weft;

/// The public key a `weft servers connect` printed.
fn public_key(stdout: &str) -> Option<String> {
    let start = stdout.find("ssh-ed25519 ")?;
    let rest = stdout.get(start..)?;
    Some(rest.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
}

#[then("the two public keys differ")]
fn the_two_keys_differ(world: &mut Weft) {
    let keys: Vec<String> = world
        .history
        .iter()
        .filter(|(command, _)| command.contains("servers connect"))
        .filter_map(|(_, outcome)| public_key(&outcome.stdout))
        .collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_ne!(keys[0], keys[1]);
}
