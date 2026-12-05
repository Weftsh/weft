//! Cloud accounts and the servers Weft creates in them, on the wire (decision 0021).

use serde::{Deserialize, Serialize};

/// An account to connect: `digitalocean`, `hetzner` or `vultr`, where to create servers, the most Weft may
/// run there, and the token (read from the provider's own environment variable by the CLI, never a flag).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectCloud {
    pub provider: String,
    pub region: String,
    pub max_servers: String,
    pub token: String,
}

impl std::fmt::Debug for ConnectCloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectCloud").field("provider", &self.provider).finish_non_exhaustive()
    }
}

/// A connected account, never its token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudView {
    pub provider: String,
    pub region: String,
    pub max_servers: u32,
    /// The servers Weft made there, by id.
    pub servers: Vec<String>,
    /// How the autoscaler treats the account: `on`, `dry-run` or `off` (decision 0025).
    #[serde(default = "scaling_on")]
    pub scaling: String,
}

fn scaling_on() -> String {
    "on".to_owned()
}

/// `clouds.scaling`'s input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetScaling {
    /// `on`, `dry-run` or `off`.
    pub mode: String,
}

/// A server created in a connected account; it installs Weft on its first boot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudServerCreated {
    pub id: String,
    pub provider: String,
    pub region: String,
    /// The provider's own id for it.
    pub machine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudServerDestroyed {
    pub id: String,
    pub provider: String,
    /// Custom domains that still reached a production by this server's address, as `ServerRemoved` says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<crate::DomainView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudDisconnected {
    pub provider: String,
}

/// The environment variable the provider's own CLI reads its token from, which `weft` reads too; `None` for
/// a provider Weft does not create servers in.
pub fn token_variable(provider: &str) -> Option<&'static str> {
    weft_domain::CloudKind::parse(provider).ok().map(weft_domain::CloudKind::token_variable)
}
