//! Servers on the wire (listed beside projects): connect, install, keys and removal.

use serde::{Deserialize, Serialize};

/// A server, as `weft servers list` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerView {
    pub id: String,
    pub agent_version: String,
    /// The release its router runs, as its agent last said. Not its agent's for a few minutes after the agent takes a
    /// release, and for longer only where the router could not move with it (decision 0115).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_version: Option<String>,
    /// `online`, `offline` when its agent has not called for a minute, `not installed` for a server
    /// connected over SSH whose agent has never called, `draining` while it is being taken out, or `removed`.
    pub status: String,
    /// Where it is reached over SSH, for a server connected that way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub first_seen: u64,
    /// When its agent last called; 0 when it never has (a server not installed yet, still being made, or removed
    /// before either).
    pub last_seen: u64,
    /// Its memory, as its agent last said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// Its public address, as its agent last said: where DNS points the names of its apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// What the apps placed on it and its marketplace services set aside.
    #[serde(default)]
    pub reserved_mb: u64,
    /// The apps placed on it: `shop`, or `shop previews`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// What it takes: `prod`, `preview`, `build`. Absent for a server whose agent has not called in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// For a server connected over SSH and not installed yet: the command that adds Weft's key to it, as
    /// `servers.connect` said, so it can be found again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_key: Option<String>,
    /// For as long as `add_key` is there: the command that installs Weft over a person's own SSH, run where they ran
    /// `weft login`. It holds no key: the CLI in it asks for the script that does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_command: Option<String>,
    /// For a server connected over SSH: `held` while Weft holds a key for it, `revoked` once `servers.revoke_key`
    /// made it hold none. Absent for a server Weft made in a cloud.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_key: Option<String>,
    /// While `ssh_key` is `held`: whether the team wants the key kept, as `servers.connect` or `servers.install` was
    /// told. Absent when Weft holds no key, and for a server Weft made in a cloud.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps_ssh_key: Option<bool>,
    /// The moves under way onto it or off it, oldest first (decision 0071). A move booked onto it holds its room in
    /// `reserved_mb` until the app is placed there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moving: Vec<crate::MoveView>,
    /// The custom domains it still forwards after a production with them moved off it, each with the record it
    /// needs at the server production runs on now: until that record changes, they reach production through this
    /// server, so it is kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<crate::DomainView>,
    /// How many of the apps it serves run, idle, sleep or wake, as it last said (decision 0097): absent when it has
    /// not said in the last three minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<crate::StatesView>,
    /// How much of its memory is free, and how many more productions or projects' previews that holds, by what placement
    /// sets aside (decision 0097): absent when its memory is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<crate::RoomView>,
    /// Whether its agent runs marketplace services, as it last said (decision 0214). Absent where it runs none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_services: bool,
    /// A live multi-step timeline while the server is being made or installed (decision 0224).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<crate::TimelineView>,
    /// Server Hygiene & Patch Status as the agent last reported (decision 0212): absent when stale or never sent.
    /// You own your server's security; this is informational posture, not managed security.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hygiene: Option<crate::HygieneView>,
    /// Whether `servers.weft_logs` switched it on to send the log lines of Weft's own agent and router to whoever runs
    /// the control plane. A release that sends none sends none then either. Absent when it is off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weft_logs: bool,
}

/// `servers.weft_logs`'s input: `on` or `off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SendWeftLogs {
    pub weft_logs: String,
}

/// Whether a server is switched on to send the log lines of Weft's own agent and router to whoever runs the control
/// plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerWeftLogs {
    pub id: String,
    pub weft_logs: bool,
    /// What is sent from now on, what is not, and to whom, in words for a person.
    pub says: String,
}

/// `servers.label`'s input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LabelServer {
    /// `prod`, `preview` or `build`, comma separated.
    pub labels: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectServer {
    /// A host name or IP address.
    pub host: String,
    /// The user to connect as [default: root].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The SSH port [default: 22].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// Whether Weft keeps its SSH key to the server [default: false]: without it, Weft takes the key off again once the
    /// server's agent has called in after the install.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_key: Option<bool>,
}

/// A server connected over SSH (decision 0016): the key to add to it, and how to install Weft on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerConnected {
    pub id: String,
    /// `user@host:port`.
    pub ssh: String,
    /// The public half of the key made for this server, for its `authorized_keys`.
    pub public_key: String,
    /// The command that adds it, run from a machine that can reach the server already.
    pub add_key: String,
    /// The command that installs Weft on it.
    pub install: String,
}

/// The script that installs Weft on one server; it holds the agent's token, so it is shown only to members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct InstallScript {
    pub id: String,
    pub script: String,
}

/// Weft installed on a server over SSH: what the server is, and what the install said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerInstalled {
    pub id: String,
    /// As the system names itself: `Ubuntu 24.04 LTS`.
    pub system: String,
    /// `x86_64` or `aarch64`.
    pub arch: String,
    /// What is fine to install on, but worth knowing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// What the install script printed.
    pub log: String,
    /// Whether Weft keeps its SSH key to the server. When it does not, it gives the key up once the server's agent has
    /// called in, within about a minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps_ssh_key: Option<bool>,
}

/// The key of the team's bucket, which a server that leaves was handed and Weft cannot take back (decision 0063): the
/// bucket takes it from anywhere until someone deletes it there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BucketKeyHeld {
    pub bucket: String,
    /// Which key it is, never its secret.
    pub access_key_id: String,
    /// What to do about it where the server is no longer trusted, for a person to read.
    pub advice: String,
}

/// A server removed from its team (decision 0063): its key reaches nothing now, and Weft holds no way into it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerRemoved {
    pub id: String,
    /// Whether Weft took itself off the server over SSH: its agent, router, apps and all they kept.
    pub taken_off: bool,
    /// When Weft could not, though it was installed there: why, and what to run on the server instead. When it
    /// could, but not take its SSH key's line out of `authorized_keys`: that line, to take out by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    /// Custom domains that still reached a production by this server's address, which it forwarded to where
    /// production runs now until it was removed (decision 0071): each with the record to make there, by hand at the
    /// domain's DNS provider. None while that server has no address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<crate::DomainView>,
    /// The key to the team's bucket it was handed, which still opens it. None where the team has no bucket, or the
    /// server's agent never called in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_key: Option<BucketKeyHeld>,
}

/// What `servers.install` may be given: a one-time password for the user Weft connects as, which Weft signs in
/// with once to add its own key and never keeps (decision 0070). The CLI reads it from `WEFT_SSH_PASSWORD` or one
/// piped line, never from its arguments. And whether Weft keeps that key.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct InstallServer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// True keeps Weft's SSH key to the server. Left out or false, the choice made earlier stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_key: Option<bool>,
}

impl std::fmt::Debug for InstallServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallServer")
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .field("keep_key", &self.keep_key)
            .finish()
    }
}

/// A server's SSH key rotated (decision 0070): Weft holds a new one, and the server lets it in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KeyRotated {
    pub id: String,
    /// Weft's new public key for the server.
    pub public_key: String,
    /// When Weft held no key to put the new one on with (it was revoked): the command that adds it, to run by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_key: Option<String>,
    /// When the old key could not be taken off the server: why, and its line to remove by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// A server's SSH key revoked (decision 0070): Weft holds none for it now, and its agent carries on over its own
/// connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KeyRevoked {
    pub id: String,
    /// Whether the key was taken off the server as well.
    pub taken_off: bool,
    /// When it could not be: why, and its line to remove by hand. Neither this nor `taken_off` when Weft held no
    /// key for the server already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

#[cfg(test)]
#[path = "left_with_a_server_tests.rs"]
mod left_with_a_server_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_install_was_given_is_shown_without_its_password() {
        let given = InstallServer { password: Some("hunter2".to_owned()), keep_key: Some(true) };
        assert_eq!(
            format!("{given:?}"),
            r#"InstallServer { password: Some("<hidden>"), keep_key: Some(true) }"#
        );
    }
}
