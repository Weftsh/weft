//! Cloud accounts and the servers Weft creates in them, on the wire (decision 0021).

use serde::{Deserialize, Serialize};

/// An account to connect: `digitalocean`, `hetzner` or `vultr`, where to create servers, the most Weft may
/// run there, and the token (read from the provider's own environment variable by the CLI, never a flag).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CloudView {
    pub provider: String,
    pub region: String,
    pub max_servers: u32,
    /// The servers Weft made there, by id.
    pub servers: Vec<String>,
    /// How the autoscaler treats the account: `on`, `dry-run` or `off` (decision 0025).
    #[serde(default = "scaling_on")]
    pub scaling: String,
    /// What one server Weft makes there costs a month, in the smallest unit of `currency` (cents), as the
    /// provider said when the account was connected or its limit last changed; absent when it did not say
    /// (decision 0073).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_cents: Option<u64>,
    /// `price_cents`' currency, ISO 4217: `USD`, `EUR`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// What the account costs a month at most, every server its limit allows, in words: `€22.55`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_a_month: Option<String>,
    /// How close it is to its limit: `room`, `near` (one server short of it) or `at-limit`.
    #[serde(default = "room")]
    pub headroom: String,
    /// What one click raises the limit to: two more; absent at the largest limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raise_to: Option<u32>,
}

fn scaling_on() -> String {
    "on".to_owned()
}

fn room() -> String {
    "room".to_owned()
}

/// `clouds.limit`'s input: the most servers Weft may run in the account, as asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SetLimit {
    pub max_servers: String,
}

/// `clouds.scaling`'s input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SetScaling {
    /// `on`, `dry-run` or `off`.
    pub mode: String,
}

/// A server created in a connected account; it installs Weft on its first boot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CloudServerCreated {
    pub id: String,
    pub provider: String,
    pub region: String,
    /// The provider's own id for it.
    pub machine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CloudServerDestroyed {
    pub id: String,
    pub provider: String,
    /// Custom domains that still reached a production by this server's address, as `ServerRemoved` says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<crate::DomainView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CloudDisconnected {
    pub provider: String,
}

/// The environment variable the provider's own CLI reads its token from, which `weft` reads too; `None` for
/// a provider Weft does not create servers in.
pub fn token_variable(provider: &str) -> Option<&'static str> {
    weft_domain::CloudKind::parse(provider).ok().map(weft_domain::CloudKind::token_variable)
}
