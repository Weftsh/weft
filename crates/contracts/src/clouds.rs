//! Cloud accounts and the servers Weft creates in them, on the wire (decision 0021).

use serde::{Deserialize, Serialize};

/// An account to connect: `digitalocean`, `hetzner` or `vultr`, where to create servers, the most Weft may
/// run there, and the token (read from the provider's own environment variable by the CLI, never a flag).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectCloud {
    pub provider: String,
    pub region: String,
    pub max_servers: String,
    pub token: String,
    /// The size of the servers Weft makes there, as the provider names it; left out or empty, the size Weft picks
    /// (2 vCPUs and about 4 GB), or the size the account already has when it is connected again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Connecting again: keep the token even where it does not see the servers or the edge address Weft made with the
    /// one before it. They are gone, or the caller's to remove.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leave_servers: bool,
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
    /// What the account costs a month at most, in words: `€22.55`. The servers it runs, at what each costs, and one of
    /// `size` for each more its limit allows; absent where one of those prices is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_a_month: Option<String>,
    /// How close it is to its limit: `room`, `near` (one server short of it) or `at-limit`.
    #[serde(default = "room")]
    pub headroom: String,
    /// What one click raises the limit to: two more; absent at the largest limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raise_to: Option<u32>,
    /// What the account costs a month at most once raised to `raise_to`, in words, as `most_a_month` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_a_month: Option<String>,
    /// At its limit with one of the team's servers nearly empty and nothing that can move there: what is unused, then why
    /// each app stays where it is and what would help, a sentence each, with commands between backticks. `clouds.list`
    /// alone says it; left out where there is nothing to say (decision 0254).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
    /// The size of the servers Weft makes there, as the provider names it: the one picked, or the one Weft picks.
    #[serde(default)]
    pub size: String,
    /// Tags every DigitalOcean droplet Weft makes for this team carries (`weft` and `weft-team-<slug>`), for Managed
    /// Postgres, Redis/Valkey and Cloud Firewall trusted sources; absent for other providers (decision 0201).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firewall_tags: Option<Vec<String>>,
}

fn scaling_on() -> String {
    "on".to_owned()
}

fn room() -> String {
    "room".to_owned()
}

/// `clouds.limit`'s input: the most servers Weft may run in the account, as asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLimit {
    pub max_servers: String,
}

/// `clouds.size`'s input: the size, as the provider names it; empty goes back to the size Weft picks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSize {
    pub size: String,
}

/// `clouds.sizes`'s input: the provider, the region, and a token for the account, used for this call alone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ListSizes {
    pub provider: String,
    pub region: String,
    pub token: String,
}

impl std::fmt::Debug for ListSizes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListSizes")
            .field("provider", &self.provider)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// One size a provider offers in a region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SizeView {
    /// The provider's name for it: `s-2vcpu-4gb`, `cx32`.
    pub size: String,
    pub vcpus: u32,
    /// Memory, in megabytes.
    pub memory_mb: u32,
    /// Disk, in gigabytes.
    pub disk_gb: u32,
    /// What one server of it costs a month there, in the smallest unit of `currency`; absent when the provider
    /// did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// Whether it is the size Weft picks when none is picked.
    pub default: bool,
}

/// The sizes a provider offers in a region, smallest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SizesView {
    pub provider: String,
    pub region: String,
    /// The size Weft picks when none is picked.
    pub default: String,
    /// The account's size, when the team has an account with the provider in this region.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub sizes: Vec<SizeView>,
}

/// `clouds.scaling`'s input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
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
    /// The key to the team's bucket it was handed, as `ServerRemoved` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_key: Option<crate::BucketKeyHeld>,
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
