//! `weft servers`: the servers apps run on. Connecting and installing one over SSH (decision 0016), and the key
//! Weft holds for it, rotated, revoked, or stood in for by a one-time password (decision 0070).

use std::io::BufRead;

use weft_contracts::{ApiError, ConnectServer, InstallServer, KeyRevoked, KeyRotated, LabelServer};

use crate::args::ServersCommand;
use crate::client::{Client, segment};
use crate::{Done, clouds, now_millis};

/// Where `weft servers install --password` reads the password when none is piped in.
pub(crate) const PASSWORD_VARIABLE: &str = "WEFT_SSH_PASSWORD";

/// What `weft servers rotate-key` or `revoke-key` did.
#[derive(Debug)]
pub(crate) enum KeyDone {
    Rotated(KeyRotated),
    Revoked(KeyRevoked),
}

pub(crate) fn execute(
    client: &Client,
    command: ServersCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    let path = |id: &str, what: &str| format!("/v1/servers/{}/{what}", segment(id));
    match command {
        ServersCommand::List => client.get("/v1/servers").map(|s| Done::Servers(s, now_millis())),
        ServersCommand::Connect { host, user, port } => {
            client.post("/v1/servers", &ConnectServer { host, user, port }).map(Done::ServerConnected)
        }
        ServersCommand::InstallScript { id } => {
            client.get(&path(&id, "install-script")).map(Done::InstallScript)
        }
        ServersCommand::Install { id, password } => {
            let password = match password {
                true => Some(crate::secret::password(env, PASSWORD_VARIABLE, input, "SSH password")?),
                false => None,
            };
            client.post(&path(&id, "install"), &InstallServer { password }).map(Done::Installed)
        }
        ServersCommand::RotateKey { id } => client
            .post(&path(&id, "rotate-key"), &serde_json::json!({}))
            .map(|rotated| Done::SshKey(KeyDone::Rotated(rotated))),
        ServersCommand::RevokeKey { id } => client
            .post(&path(&id, "revoke-key"), &serde_json::json!({}))
            .map(|revoked| Done::SshKey(KeyDone::Revoked(revoked))),
        ServersCommand::Create { provider } => clouds::create(client, &provider),
        ServersCommand::Destroy { id } => clouds::destroy(client, &id),
        ServersCommand::Remove { id } => clouds::remove(client, &id),
        ServersCommand::Label { id, labels } => client
            .put(&path(&id, "labels"), &LabelServer { labels })
            .map(|server| Done::Servers(vec![server], now_millis())),
    }
}

/// What a rotation or revocation did, in words.
pub(crate) fn text(done: &KeyDone) -> String {
    match done {
        KeyDone::Rotated(KeyRotated { id, add_key: Some(add), .. }) => format!(
            "Made a new SSH key for {id}. Weft held none to put it on the server with, so add it there by hand:\n  \
             {add}"
        ),
        KeyDone::Rotated(KeyRotated { id, left: Some(left), .. }) => {
            format!(
                "Rotated {id}'s SSH key: the new one is on the server, and Weft uses it from now on.\n{left}"
            )
        }
        KeyDone::Rotated(KeyRotated { id, .. }) => {
            format!(
                "Rotated {id}'s SSH key: the new one is on the server, checked, and the old one is off it."
            )
        }
        KeyDone::Revoked(KeyRevoked { id, left: Some(left), .. }) => format!(
            "Weft holds no SSH key for {id} now. Its agent carries on over its own connection.\n{left}"
        ),
        KeyDone::Revoked(KeyRevoked { id, taken_off: true, .. }) => format!(
            "Weft holds no SSH key for {id} now, and the key is off the server. Its agent carries on over its own \
             connection; `weft servers rotate-key {id}` makes a key to add when Weft needs to reach it again."
        ),
        KeyDone::Revoked(KeyRevoked { id, .. }) => format!("Weft held no SSH key for {id} already."),
    }
}

pub(crate) fn json(done: &KeyDone) -> serde_json::Result<String> {
    match done {
        KeyDone::Rotated(rotated) => serde_json::to_string_pretty(rotated),
        KeyDone::Revoked(revoked) => serde_json::to_string_pretty(revoked),
    }
}
