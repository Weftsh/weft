//! Cloud accounts a team connects so Weft can create servers in them (PRD, "Autoscaling"; decision 0021).

use crate::ids::{ServerId, TeamId};
use crate::time::Timestamp;

/// The providers Weft creates servers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CloudKind {
    DigitalOcean,
    Hetzner,
    Vultr,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a cloud Weft creates servers in: digitalocean, hetzner or vultr")]
pub struct CloudKindError(pub String);

impl CloudKind {
    pub const ALL: [Self; 3] = [Self::DigitalOcean, Self::Hetzner, Self::Vultr];

    pub fn parse(text: &str) -> Result<Self, CloudKindError> {
        match text.trim().to_ascii_lowercase().as_str() {
            "digitalocean" | "do" => Ok(Self::DigitalOcean),
            "hetzner" | "hcloud" => Ok(Self::Hetzner),
            "vultr" => Ok(Self::Vultr),
            other => Err(CloudKindError(other.to_owned())),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DigitalOcean => "digitalocean",
            Self::Hetzner => "hetzner",
            Self::Vultr => "vultr",
        }
    }

    /// The size Weft picks (customers never pick sizes): 2 vCPUs and 4 GB of memory, a little under or over.
    pub const fn size(self) -> &'static str {
        match self {
            Self::DigitalOcean => "s-2vcpu-4gb",
            Self::Hetzner => "cx22",
            Self::Vultr => "vc2-2c-4gb",
        }
    }

    /// The environment variable its own CLI reads the token from, which `weft` reads too.
    pub const fn token_variable(self) -> &'static str {
        match self {
            Self::DigitalOcean => "DIGITALOCEAN_TOKEN",
            Self::Hetzner => "HCLOUD_TOKEN",
            Self::Vultr => "VULTR_API_KEY",
        }
    }
}

/// A connected account: where to create servers, the most Weft may run there, and the token, sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudAccount {
    /// The team that connected it (decision 0041): each team has its own, one per provider.
    pub team: TeamId,
    pub kind: CloudKind,
    pub region: String,
    /// The one admin setting (PRD): the most servers Weft may run in the account.
    pub max_servers: u32,
    /// Whether the autoscaler acts in the account, only says what it would do, or leaves it alone.
    pub scaling: ScalingMode,
    pub sealed_token: Vec<u8>,
    pub created_at: Timestamp,
}

/// What the autoscaler does in an account (decision 0025).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScalingMode {
    /// Adds and removes servers as load changes: what connecting an account means.
    #[default]
    On,
    /// Writes what it would do in the activity log, and does nothing.
    DryRun,
    /// Leaves the account to people: servers are made and removed only by `weft servers create` and
    /// `destroy`.
    Off,
}

impl ScalingMode {
    pub const ALL: [Self; 3] = [Self::On, Self::DryRun, Self::Off];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::DryRun => "dry-run",
            Self::Off => "off",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == text.trim())
    }
}

/// A server Weft created in a connected account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudServer {
    pub id: ServerId,
    /// The team in whose account it was made.
    pub team: TeamId,
    pub kind: CloudKind,
    /// The provider's own id for it.
    pub machine: String,
    pub region: String,
    pub created_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_cloud_as_people_name_it() {
        assert_eq!(CloudKind::parse("DigitalOcean"), Ok(CloudKind::DigitalOcean));
        assert_eq!(CloudKind::parse("do"), Ok(CloudKind::DigitalOcean));
        assert_eq!(CloudKind::parse(" hetzner "), Ok(CloudKind::Hetzner));
        assert!(CloudKind::parse("aws").is_err());
        for kind in CloudKind::ALL {
            assert_eq!(CloudKind::parse(kind.as_str()), Ok(kind));
        }
    }
}
