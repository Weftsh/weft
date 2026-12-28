//! A team's edge address (decision 0086, `specs/tla/EdgeAddress.tla`): an address the provider can move between
//! servers in one connected cloud account, on the holder (to which the provider routes it) and, once a second
//! eligible server is online, the standby, which takes it when the holder stops. Which servers may hold it is the
//! model's `May` and which can right now its `Eligible`; which one a pass chooses is in `edge_chosen`.

use core::net::IpAddr;
use std::collections::BTreeSet;
use std::time::Duration;

use crate::cloud::{CloudKind, CloudServer};
use crate::dns::RECORD_TTL_SECONDS;
pub use crate::edge_asked::EdgeAsked;
use crate::edge_chosen::QUIET_HOLDER_KEEPS;
use crate::ids::{ServerId, TeamId};
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

#[path = "edge_words.rs"]
mod words;
pub use words::{changed, not_given_back, not_routed, turned_off, turned_on};

/// A team's edge, as the control plane keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeRecord {
    pub team: TeamId,
    /// The account the address and both servers are in.
    pub cloud: CloudKind,
    /// The provider's own id for the address.
    pub address_id: String,
    pub address: IpAddr,
    /// The region it was made in, which the account's may no longer be; `None` for one made before Weft kept it.
    pub region: Option<String>,
    /// The server the address is to be routed to; `None` while no server of the account can hold it.
    pub holder: Option<ServerId>,
    /// The server that takes it next.
    pub standby: Option<ServerId>,
    /// The servers the provider may route the address to (the model's `routes`), whatever became of them: the one a pass
    /// last read it at, and each it was asked to move it to since. The holder alone once a pass has read it there, and
    /// none while nothing is known, as for an edge from before Weft kept them.
    pub routes: BTreeSet<ServerId>,
    /// The server a pass last read the address at, once it was where it is to be; none from when a move is about to be
    /// asked for, and while no pass has, as when edge mode was just turned on or for an edge from before Weft kept it.
    /// Whether the address is there still is `rests_at`.
    pub read_at: Option<ServerId>,
    /// Moves on with each change of the holder or the standby, and as it is turned off: what the store's
    /// compare-and-set compares.
    pub revision: u64,
    /// When edge mode was turned on.
    pub since: Timestamp,
    /// When it was turned off: names point at their servers again from the next pass over them, and the address is
    /// given back once resolvers have let it go (`given_back_at`).
    pub ending: Option<Timestamp>,
    /// When a pass over Weft's names first left none of them at the address, having read the edge as it stands
    /// (`revision`) with none belonging there (`has_names`): none is there since. One whose change the DNS provider
    /// refused is there still. Forgotten as the edge changes.
    pub names_left: Option<Timestamp>,
}

impl EdgeRecord {
    /// Whether the edge names `server`, as holder or standby: such a server passes the team's requests, and is not
    /// destroyed.
    pub fn names(&self, server: &ServerId) -> bool {
        self.holder.as_ref() == Some(server) || self.standby.as_ref() == Some(server)
    }

    /// Whether the address may be routed to `server`, so that visitors arrive there.
    pub fn may_be_routed_to(&self, server: &ServerId) -> bool {
        self.routes.contains(server)
    }

    /// Whether `server` keeps its place among the team's servers at `now` for the edge: while the edge names it, or the
    /// address may be routed to it and somebody is led there. One that left is told no more where the apps run
    /// (`EdgeAddressToldMC.must-fail-retired` and `must-fail-arriving`).
    pub fn keeps(&self, server: &ServerId, now: Timestamp) -> bool {
        self.names(server) || (self.may_be_routed_to(server) && self.leads_somebody(now))
    }

    /// Whether anybody may be led to the address at `now`: with a holder the names are there, and with none until
    /// resolvers have let them go.
    pub fn leads_somebody(&self, now: Timestamp) -> bool {
        self.holder.is_some() || self.leads_nobody_at().is_none_or(|at| now < at)
    }

    /// `routes`, once a pass has read the address at `at` (`None` for no server of Weft's): the holder alone where it is
    /// there, and otherwise the holder too, to which the provider is then asked to move it. None that it was asked for
    /// before is dropped until then, as the provider says yes before it has moved the address, and may fail to, and its
    /// answer can be lost (`EdgeAddressToldMC.must-fail-accepted`, `must-fail-two` and `must-fail-heard`).
    pub fn routes_read(&self, at: Option<&ServerId>) -> BTreeSet<ServerId> {
        let before = if at.is_some() && at == self.holder.as_ref() { None } else { Some(&self.routes) };
        before.into_iter().flatten().chain(at).chain(self.holder.as_ref()).cloned().collect()
    }

    /// The holder, while the address was last read there and no move was to be asked for since (the model's
    /// `RestsWhereRead`). `routes` must say so too: a control plane of the release before writes those, and knows nothing
    /// of `read_at`.
    pub fn rests_at(&self) -> Option<&ServerId> {
        let holder = self.holder.as_ref().filter(|holder| self.read_at.as_ref() == Some(*holder))?;
        (self.routes.len() == 1 && self.routes.contains(holder)).then_some(holder)
    }

    /// Whether every name of the team points at the address: from when it is turned on until it is turned off.
    pub const fn on(&self) -> bool {
        self.ending.is_none()
    }

    /// Whether the team's names belong at the address: while the edge is on and a server holds it.
    pub const fn has_names(&self) -> bool {
        self.on() && self.holder.is_some()
    }

    /// When nobody is led to the address any more: two of DNS's TTLs after the names left it, so a resolver that
    /// answered with it just before has let it go. `None` until they have. Until then the servers that carried it go on
    /// answering there (`specs/tla/EdgeGivenBack.tla`).
    pub fn leads_nobody_at(&self) -> Option<Timestamp> {
        self.names_left.map(|at| at.plus(Duration::from_secs(u64::from(2 * RECORD_TTL_SECONDS))))
    }

    /// When that is, as a person is told.
    pub fn leads_nobody_when(&self) -> String {
        self.leads_nobody_at().map_or_else(
            || "two minutes after the last of Weft's names has left it".to_owned(),
            |at| format!("at {}", at.to_the_minute()),
        )
    }

    /// When the address of an edge turned off may be given back: not while anybody is led there, as the provider hands
    /// it to its next customer, who would answer for them.
    pub fn given_back_at(&self) -> Option<Timestamp> {
        self.ending?;
        self.leads_nobody_at()
    }

    /// When it is given back, as a person is told, once edge mode was turned off.
    pub fn given_back_when(&self) -> Option<String> {
        self.ending?;
        Some(self.leads_nobody_when())
    }
}

impl CloudKind {
    /// Whether the provider leaves it to the server to answer for an address it routes there, so the address must be
    /// on the server's interface: Hetzner's and Vultr's do; DigitalOcean delivers a Reserved IP to the droplet's own
    /// anchor address.
    pub const fn edge_on_interface(self) -> bool {
        matches!(self, Self::Hetzner | Self::Vultr)
    }

    /// Whether the provider routes an address made in the region `address` to a server in `server`: a DigitalOcean or
    /// Vultr Reserved IP within its own region alone, and a Hetzner Floating IP within its location's network zone.
    pub fn routes_between(self, address: &str, server: &str) -> bool {
        address.eq_ignore_ascii_case(server)
            || self == Self::Hetzner
                && network_zone(address).is_some_and(|zone| Some(zone) == network_zone(server))
    }
}

/// The network zone of a Hetzner location that has more than one, as Hetzner's list of locations gives them; any other
/// location is taken to be alone in its own.
fn network_zone(location: &str) -> Option<&'static str> {
    ["fsn1", "nbg1", "hel1"].iter().any(|l| l.eq_ignore_ascii_case(location)).then_some("eu-central")
}

/// Why a server cannot hold the edge address, or must give it up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// Not one of the servers Weft made in the account.
    Elsewhere,
    /// The provider has not said yet which machine it is, so nothing can be routed to it.
    NotSaidYet,
    /// In a region the provider does not route the address to.
    AnotherRegion,
    /// Draining or retired: on its way out of the pool.
    Leaving,
    /// Not labelled `prod`.
    NotProduction,
    /// Its agent has not called for a minute.
    Offline,
    /// The same, and its router did not answer when it was asked.
    NotReached,
    /// The same for `QUIET_HOLDER_KEEPS`, whatever its router answers.
    LongQuiet,
    /// Its agent said its router stopped answering.
    RouterDown,
    /// The provider needs the address on the server's interface, and the server cannot add it.
    NoInterface,
}

impl Unfit {
    /// What became of `server`, for the activity log and refusals.
    pub fn why(self, server: &ServerId) -> String {
        match self {
            Self::Elsewhere => format!("{server} is not in the account"),
            Self::NotSaidYet => format!("the cloud has not said yet which machine {server} is"),
            Self::AnotherRegion => {
                format!("{server} is in another region, where the provider does not route the address")
            }
            Self::Leaving => format!("{server} is leaving the pool"),
            Self::NotProduction => format!("{server} no longer takes production"),
            Self::Offline => format!("{server} went offline"),
            Self::NotReached => format!("{server} went offline and its router was not reached"),
            Self::LongQuiet => {
                format!("{server}'s agent has not called for {} minutes", QUIET_HOLDER_KEEPS.as_secs() / 60)
            }
            Self::RouterDown => format!("{server}'s router stopped answering"),
            Self::NoInterface => format!("{server} cannot add the address to itself"),
        }
    }
}

/// Whether `server` may hold an edge address made in `region` of an account of `cloud` at all (the model's `May`;
/// `None` where the region is not known), Weft having made it there in the region `made_in`, or not at all: in a region
/// the provider routes the address to, active, labelled `prod`, and able to add the address to itself where the provider
/// needs that. Whether it can right now is `fitness`.
pub fn may_hold(
    server: &ServerRecord,
    made_in: Option<&str>,
    cloud: CloudKind,
    region: Option<&str>,
) -> Result<(), Unfit> {
    let Some(made_in) = made_in else { return Err(Unfit::Elsewhere) };
    if region.is_some_and(|region| !cloud.routes_between(region, made_in)) {
        Err(Unfit::AnotherRegion)
    } else if server.standing != Standing::Active {
        Err(Unfit::Leaving)
    } else if !server.labels.iter().any(|label| label.as_str() == "prod") {
        Err(Unfit::NotProduction)
    } else if cloud.edge_on_interface() && !server.edge_ready {
        Err(Unfit::NoInterface)
    } else {
        Ok(())
    }
}

/// Whether `server` can hold the address right now: it may (`may_hold`), is online, and its router answers.
pub fn fitness(
    server: &ServerRecord,
    made_in: Option<&str>,
    cloud: CloudKind,
    region: Option<&str>,
    now: Timestamp,
) -> Result<(), Unfit> {
    may_hold(server, made_in, cloud, region)?;
    if server.connection(now) == Connection::Offline {
        Err(Unfit::Offline)
    } else if server.router_down {
        Err(Unfit::RouterDown)
    } else {
        Ok(())
    }
}

/// The region an address is in: `region`, as kept with it, or where that is not known, its holder's among the servers
/// `made` in the account.
pub fn region_of<'a>(
    region: Option<&'a str>,
    holder: Option<&ServerId>,
    made: &'a [CloudServer],
) -> Option<&'a str> {
    region.or_else(|| made.iter().find(|m| Some(&m.id) == holder).map(|m| m.region.as_str()))
}

/// Those of the team's `servers` that have a part in its `edge`, Weft having made `made` for the team: each that may
/// come to hold the address, whether or not it could right now, so that it can answer for every app before the address
/// reaches it; each the edge names; and each the address may still be routed to, whatever became of it, until its machine
/// is destroyed, whose own address the provider then gives to somebody else. `servers` are to be read before `edge`: read
/// after it, one that took the address in between and then left the pool would seem to have no part while the address is
/// routed to it (`EdgeAddressToldMC.must-fail-edgefirst`).
pub fn with_a_part(edge: &EdgeRecord, servers: &[ServerRecord], made: &[CloudServer]) -> BTreeSet<ServerId> {
    let region = region_of(edge.region.as_deref(), edge.holder.as_ref(), made);
    let may = |server: &&ServerRecord| {
        let row = made.iter().find(|m| m.id == server.id && m.kind == edge.cloud);
        let made_in = row.map(|m| m.region.as_str());
        let believed = edge.names(&server.id) || row.is_some() && edge.may_be_routed_to(&server.id);
        believed || may_hold(server, made_in, edge.cloud, region).is_ok()
    };
    servers.iter().filter(may).map(|server| server.id.clone()).collect()
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "edge_rests_tests.rs"]
mod rests_tests;
