//! Cloud accounts a team connects so Weft can create servers in them (PRD, "Autoscaling"; decision 0021).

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
        format!(
            "held at the limit of {} in {}: {}",
            servers(self.max_servers),
            self.kind.as_str(),
            self.raise()
        )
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

    #[test]
    fn says_what_each_providers_token_may_do_in_its_own_words() {
        let needs = |kind: CloudKind| kind.token_needs();
        for scope in ["droplet:create", "droplet:delete", "sizes:read", "regions:read", "reserved_ip:update"]
        {
            assert!(needs(CloudKind::DigitalOcean).contains(scope), "{scope}");
        }
        assert!(needs(CloudKind::Hetzner).contains("Read & Write token of a project kept for Weft"));
        for action in ["compute.instance.Create", "compute.instance.Delete", "account.plan.List"] {
            assert!(needs(CloudKind::Vultr).contains(action), "{action}");
        }
    }

    #[test]
    fn says_near_and_at_the_limit_with_the_command_that_raises_it() {
        let account = |max_servers| CloudAccount {
            team: TeamId::first(),
            kind: CloudKind::Hetzner,
            region: "fsn1".to_owned(),
            max_servers,
            scaling: ScalingMode::On,
            sealed_token: Vec::new(),
            created_at: Timestamp::from_millis(0),
            price: None,
            size: None,
        };
        assert_eq!(account(5).added("srv_a", 3), "added srv_a in hetzner");
        assert_eq!(
            account(5).added("srv_a", 4),
            "added srv_a in hetzner, near its limit: 4 of 5 servers, so one more and Weft adds no more; raise it \
             with `weft clouds limit hetzner 7`"
        );
        assert_eq!(
            account(1).added("srv_a", 1),
            "added srv_a in hetzner, which brings it to its limit of 1 server: raise it with `weft clouds limit \
             hetzner 3`"
        );
        assert_eq!(
            account(5).held(),
            "held at the limit of 5 servers in hetzner: raise it with `weft clouds limit hetzner 7`"
        );
        assert_eq!((account(99).raised(), account(100).raised()), (Some(100), None));
    }

    #[test]
    fn an_account_makes_servers_of_the_size_picked_or_else_the_one_weft_picks() {
        let mut account = CloudAccount {
            team: TeamId::first(),
            kind: CloudKind::DigitalOcean,
            region: "sfo3".to_owned(),
            max_servers: 3,
            scaling: ScalingMode::On,
            sealed_token: Vec::new(),
            created_at: Timestamp::from_millis(0),
            price: None,
            size: None,
        };
        assert_eq!(account.size(), "s-2vcpu-4gb");
        account.size = Some(String::new());
        assert_eq!(account.size(), "s-2vcpu-4gb", "an empty size is none picked");
        account.size = Some("s-4vcpu-8gb".to_owned());
        assert_eq!(account.size(), "s-4vcpu-8gb");
    }

    #[test]
    fn reads_a_size_as_the_provider_names_it_and_refuses_what_none_names() {
        assert_eq!(asked_size(""), Ok(None));
        assert_eq!(asked_size("   "), Ok(None));
        assert_eq!(asked_size(" S-4VCPU-8GB "), Ok(Some("s-4vcpu-8gb".to_owned())));
        assert_eq!(asked_size("cpx31"), Ok(Some("cpx31".to_owned())));
        assert_eq!(asked_size("vc2-2c-4gb"), Ok(Some("vc2-2c-4gb".to_owned())));
        for bad in ["s 2vcpu", "a/b", "cx22;drop", &"x".repeat(65)] {
            assert_eq!(asked_size(bad), Err(SizeError(bad.to_owned())), "{bad}");
        }
    }

    #[test]
    fn near_is_one_server_short_of_the_limit_with_one_running() {
        let cases = [
            (0, 1, Headroom::Room),
            (1, 1, Headroom::AtLimit),
            (0, 2, Headroom::Room),
            (1, 2, Headroom::Near),
        ];
        let more = [
            (3, 5, Headroom::Room),
            (4, 5, Headroom::Near),
            (5, 5, Headroom::AtLimit),
            (6, 5, Headroom::AtLimit),
        ];
        for (running, max, headroom) in cases.into_iter().chain(more) {
            assert_eq!(Headroom::of(running, max), headroom, "{running} of {max}");
        }
    }
}
