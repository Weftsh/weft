//! `weft servers`: the servers apps run on. Connecting and installing one over SSH (decision 0016), and the key
//! Weft holds for it, rotated, revoked, or stood in for by a one-time password (decision 0070).

use std::io::BufRead;

use weft_contracts::{
    ApiError, ConnectServer, InstallServer, KeyRevoked, KeyRotated, LabelServer, SendWeftLogs,
    ServerConnected, ServerDrained, ServerInstalled, ServerUndrained,
};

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
        ServersCommand::Diagnose { id } => {
            client.get(&path(&id, "diagnose")).map(|d| Done::Diagnosis(Box::new(d)))
        }
        ServersCommand::Connect { host, user, port, keep_key } => {
            let asked = ConnectServer { host, user, port, keep_key: keep_key.then_some(true) };
            client.post("/v1/servers", &asked).map(|made| Done::ServerConnected(made, keep_key))
        }
        ServersCommand::InstallScript { id } => {
            client.get(&path(&id, "install-script")).map(Done::InstallScript)
        }
        ServersCommand::Install { id, password, keep_key } => {
            let password = match password {
                true => Some(crate::secret::password(env, PASSWORD_VARIABLE, input, "SSH password")?),
                false => None,
            };
            let asked = InstallServer { password, keep_key: keep_key.then_some(true) };
            client.post(&path(&id, "install"), &asked).map(Done::Installed)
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
        ServersCommand::Drain { id } => {
            client.post(&path(&id, "drain"), &serde_json::json!({})).map(Done::ServerDrained)
        }
        ServersCommand::Undrain { id } => {
            client.post(&path(&id, "undrain"), &serde_json::json!({})).map(Done::ServerUndrained)
        }
        ServersCommand::Label { id, labels } => client
            .put(&path(&id, "labels"), &LabelServer { labels })
            .map(|server| Done::Servers(vec![server], now_millis())),
        ServersCommand::WeftLogs { id, weft_logs } => {
            client.put(&path(&id, "weft-logs"), &SendWeftLogs { weft_logs }).map(Done::WeftLogs)
        }
    }
}

/// What connecting a server did and what comes next, and whether the key made for it is `kept` after the install.
pub(crate) fn connected(server: &ServerConnected, kept: bool) -> String {
    let id = &server.id;
    let key = if kept {
        keeps_key(id)
    } else {
        format!(
            "Weft takes its key off {id} again once the server's agent has called in: `--keep-key` keeps it."
        )
    };
    format!(
        "Connected {id} ({}). Weft made it a key of its own; add the public half to the server:\n  {}\n{key}\n\
         Then install Weft on it. Weft checks the server over SSH first, and installs nothing on one that \
         cannot run it:\n  {}",
        server.ssh, server.add_key, server.install
    )
}

fn keeps_key(id: &str) -> String {
    format!("Weft keeps its SSH key to {id}. `weft servers revoke-key {id}` takes it off.")
}

/// What an install did, and what becomes of Weft's key, where the control plane says so.
pub(crate) fn installed_on(installed: &ServerInstalled) -> String {
    let id = &installed.id;
    let mut lines = vec![format!(
        "Installed Weft on {id} ({}, {}). Its agent dials out to the control plane, and the server shows as \
         online in `weft servers list` within seconds.",
        installed.system, installed.arch
    )];
    lines.extend(installed.keeps_ssh_key.map(|kept| {
        if kept {
            return keeps_key(id);
        }
        format!(
            "Weft gives up its SSH key to {id} once the server's agent has called in, within about a minute. To give \
             Weft a new one later: `weft servers rotate-key {id}`."
        )
    }));
    lines.extend(installed.warnings.iter().map(|w| format!("Warning: {w}")));
    lines.extend(installed.log.lines().map(|line| format!("  | {line}")));
    lines.join("\n")
}

/// What becomes of the marketplace `services` on `id`, which is drained; nothing where it has none.
fn staying(id: &str, services: &[String]) -> Option<String> {
    let (last, before) = services.split_last()?;
    if before.is_empty() {
        return Some(format!(
            "{last} stays on {id} and goes on running: a service does not move. To have it on another server, back it \
             up, delete it once the backup is complete, then provision it there, restore the backup and link it to its \
             apps again."
        ));
    }
    Some(format!(
        "{} and {last} stay on {id} and go on running: a service does not move. To have one on another server, back it \
         up, delete it once its backup is complete, then provision it there, restore the backup and link it to its apps \
         again.",
        before.join(", ")
    ))
}

/// What a drain began, in words: the move, the services that stay, then each custom domain's record to change by hand,
/// last, so each copies whole.
pub(crate) fn drained(drained: &ServerDrained) -> String {
    let id = &drained.id;
    let mut lines = vec![match (&drained.moving, drained.apps) {
        (_, 0) => format!("{id} is draining, and runs no apps."),
        (Some(moving), 1) => format!("Moving {} from {} to {}.", moving.app, moving.from, moving.to),
        (Some(moving), 2) => format!(
            "Moving {} from {} to {}: {id} is draining, and its other app moves after it.",
            moving.app, moving.from, moving.to
        ),
        (Some(moving), apps) => format!(
            "Moving {} from {} to {}: {id} is draining, and its other {} apps move after it, one at a time.",
            moving.app,
            moving.from,
            moving.to,
            apps - 1
        ),
        (None, _) => format!("{id} is draining: its apps move off it one at a time."),
    }];
    lines.extend(staying(id, &drained.services));
    let to = drained.moving.as_ref().map_or("the new server", |moving| moving.to.as_str());
    for domain in &drained.repoint {
        match domain.records.as_slice() {
            [] => lines.push(format!(
                "point {}'s A record at {to}'s address, which its agent has not said yet",
                domain.domain
            )),
            records => lines.extend(records.iter().map(|record| {
                format!(
                    "point {}'s {} record at {to}'s address, {}",
                    domain.domain, record.kind, record.value
                )
            })),
        }
    }
    lines.join("\n")
}

/// What stopping a drain did, in words.
pub(crate) fn undrained(undrained: &ServerUndrained) -> String {
    let id = &undrained.id;
    match (&undrained.moving, undrained.was_draining) {
        (_, false) => format!("{id} was not draining: it takes apps."),
        (None, true) => format!("{id} takes apps again. The apps already moved off it stay moved."),
        (Some(moving), true) => format!(
            "{id} takes apps again. {} still moves to {}, as it had begun to; nothing more moves off {id}.",
            moving.app, moving.to
        ),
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
