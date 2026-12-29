//! Cloud accounts a team connects so Weft can create servers in them (PRD, "Autoscaling"; decision 0021).

use crate::connect::Arch;
use crate::ids::{ServerId, TeamId};
use crate::machine_id::MachineId;
use crate::price::MonthlyPrice;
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

    /// The size Weft picks unless a team picks another for its account: 2 vCPUs and 4 GB of memory, a little
    /// under or over.
    pub const fn size(self) -> &'static str {
        match self {
            Self::DigitalOcean => "s-2vcpu-4gb",
            Self::Hetzner => "cx22",
            Self::Vultr => "vc2-2c-4gb",
        }
    }

    /// The kind of processor the servers Weft makes there have: only sizes that run the x86 image are offered
    /// (`crates/adapters/cloud/src/sizes.rs`).
    pub const fn arch(self) -> Arch {
        match self {
            Self::DigitalOcean | Self::Hetzner | Self::Vultr => Arch::X86_64,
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

    /// The token to give Weft: the least the provider lets one hold that still makes, lists and removes Weft's
    /// servers and, for an edge address, its floating one, as each provider's own docs name it (decision 0171).
    pub const fn token_needs(self) -> &'static str {
        match self {
            Self::DigitalOcean => {
                "A personal access token with custom scopes: droplet:create, droplet:read, droplet:delete, \
                 image:read, tag:create, sizes:read and regions:read, and for an edge address reserved_ip:create, \
                 reserved_ip:read, reserved_ip:update and reserved_ip:delete. Give it an expiration, and connect \
                 again with a new token before it runs out."
            }
            Self::Hetzner => {
                "A Read & Write token of a project kept for Weft's servers alone: a Hetzner token opens its \
                 whole project, so one of its own keeps Weft out of everything else."
            }
            Self::Vultr => {
                "An API key of an organization user kept for Weft, whose policy allows compute.instance.Create, \
                 compute.instance.Read, compute.instance.List, compute.instance.Delete and account.plan.List, and \
                 for an edge address network.reservedip.Create, Read, List, Update and Delete. Give it an \
                 expiration date, and connect again with a new key before it runs out."
            }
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
    /// What one server Weft makes there costs a month, as the provider said when the account was connected or its
    /// limit last changed; `None` when it did not say (decision 0073).
    pub price: Option<MonthlyPrice>,
    /// The size the team picked for the servers Weft makes there, as the provider names it; `None` for the size
    /// Weft picks ([`CloudKind::size`]), which every account connected before sizes could be picked has.
    pub size: Option<String>,
}

/// The longest a provider's name for a size may be.
const LONGEST_SIZE: usize = 64;

/// A size as a team asked for it: trimmed and lowercased, as providers name them; `None` when none was asked (empty),
/// which means the size Weft picks, or the one the account already has.
///
/// # Errors
/// [`SizeError`] when it is not a name a provider gives a size: letters, digits, `-`, `_` and `.`.
pub fn asked_size(asked: &str) -> Result<Option<String>, SizeError> {
    let size = asked.trim().to_ascii_lowercase();
    if size.is_empty() {
        return Ok(None);
    }
    let named = size.len() <= LONGEST_SIZE
        && size.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if named { Ok(Some(size)) } else { Err(SizeError(asked.trim().to_owned())) }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a size name: a provider names its sizes with letters, digits, `-`, `_` and `.`")]
pub struct SizeError(pub String);

/// The most servers an account may be allowed, whatever is asked.
pub const LARGEST_LIMIT: u32 = 100;

impl CloudAccount {
    /// The size of the servers Weft makes there: the one picked, or else the one Weft picks.
    pub fn size(&self) -> &str {
        self.size.as_deref().filter(|s| !s.is_empty()).unwrap_or_else(|| self.kind.size())
    }

    /// What the account costs a month at most with `limit` servers allowed: the servers `kept` there at what each costs,
    /// which a size picked since does not change, and the rest at what one costs now. `None` where that is not known.
    pub fn most_a_month(&self, kept: &[CloudServer], limit: u32) -> Option<MonthlyPrice> {
        let each = self.price.as_ref()?;
        let more = limit.saturating_sub(u32::try_from(kept.len()).unwrap_or(u32::MAX));
        kept.iter().try_fold(each.times(more), |most, server| most.plus(&self.costs(server, each)?))
    }

    /// What `server` costs a month, a server made there now costing `now`: what the provider said as it was made, and
    /// where it is of the size and in the region the account makes them in still, no less than `now`, as a provider that
    /// raises a price may raise it for the servers that run. `None` for another whose price was never said.
    fn costs(&self, server: &CloudServer, now: &MonthlyPrice) -> Option<MonthlyPrice> {
        let as_now =
            server.size.as_deref().is_none_or(|size| size == self.size()) && server.region == self.region;
        match &server.price {
            Some(then) if as_now && then.currency == now.currency && then.cents < now.cents => {
                Some(now.clone())
            }
            Some(then) => Some(then.clone()),
            None => as_now.then(|| now.clone()),
        }
    }

    /// What one click raises its limit to (decision 0073): two more, within the largest; `None` at the largest.
    pub fn raised(&self) -> Option<u32> {
        (self.max_servers < LARGEST_LIMIT).then(|| raised(self.max_servers))
    }

    /// What the autoscaler writes when it adds `server`, the account then keeping `kept` servers: near or at its
    /// limit, it says so with the command that raises it, once, in that one entry (decision 0073).
    pub fn added(&self, server: &str, kept: u32) -> String {
        let (kind, max) = (self.kind.as_str(), self.max_servers);
        match Headroom::of(kept, max) {
            Headroom::Room => format!("added {server} in {kind}"),
            Headroom::Near => format!(
                "added {server} in {kind}, near its limit: {kept} of {max} servers, so one more and Weft adds no \
                 more; {}",
                self.raise()
            ),
            Headroom::AtLimit => {
                format!(
                    "added {server} in {kind}, which brings it to its limit of {}: {}",
                    servers(max),
                    self.raise()
                )
            }
        }
    }

    /// What the autoscaler writes when it holds at the limit, with the command that raises it.
    pub fn held(&self) -> String {
        format!("held {} in {}: {}", self.at_limit(), self.kind.as_str(), self.raise())
    }

    /// Its limit, as a hold there names it: in what the autoscaler writes, and in the reason under it.
    pub fn at_limit(&self) -> String {
        format!("at the limit of {}", servers(self.max_servers))
    }

    fn raise(&self) -> String {
        format!("raise it with `weft clouds limit {} {}`", self.kind.as_str(), raised(self.max_servers))
    }
}

/// `1 server`, `5 servers`.
fn servers(count: u32) -> String {
    if count == 1 { "1 server".to_owned() } else { format!("{count} servers") }
}

/// Two more than `max`, within the largest limit: the raise the activity log and the Servers page offer.
pub fn raised(max: u32) -> u32 {
    max.saturating_add(2).min(LARGEST_LIMIT)
}

/// How close an account is to its limit (decision 0073).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Headroom {
    /// Two or more servers short of it, or none running.
    Room,
    /// One server short of it, with at least one running: the next server Weft makes is its last.
    Near,
    /// Every server it allows: Weft makes no more.
    AtLimit,
}

impl Headroom {
    pub const fn of(running: u32, max: u32) -> Self {
        if running >= max {
            Self::AtLimit
        } else if running > 0 && running + 1 == max {
            Self::Near
        } else {
            Self::Room
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::Near => "near",
            Self::AtLimit => "at-limit",
        }
    }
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
    /// The provider's own id for it; none while it is a reservation, whose answer has not come or never will.
    pub machine: Option<MachineId>,
    pub region: String,
    pub created_at: Timestamp,
    /// The size it was made of, as the provider names it; `None` when nothing was kept of it.
    pub size: Option<String>,
    /// What one of that size cost a month as it was made, as the provider said; `None` when it did not say.
    pub price: Option<MonthlyPrice>,
}

#[cfg(test)]
#[path = "cloud_cost_tests.rs"]
mod cost_tests;

#[cfg(test)]
#[path = "cloud_tests.rs"]
mod tests;
