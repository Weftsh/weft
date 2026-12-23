//! A team's edge address (decision 0086, `specs/tla/EdgeAddress.tla`): an address the provider can move between
//! servers in one connected cloud account, on the holder (to which the provider routes it) and, once a second
//! eligible server is online, the standby, which takes it when the holder stops. Which servers may hold it is the
//! model's `May`, which can right now its `Eligible`, and which a pass chooses its `Chosen`.

use core::net::IpAddr;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::cloud::{CloudKind, CloudServer};
use crate::dns::RECORD_TTL_SECONDS;
use crate::ids::{ServerId, TeamId};
use crate::placement::{Placement, ServerCapacity, capacities};
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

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
    /// Moves on with each change of the holder or the standby, and as it is turned off: what the store's
    /// compare-and-set compares.
    pub revision: u64,
    /// When edge mode was turned on.
    pub since: Timestamp,
    /// When it was turned off: names point at their servers again from the next pass over them, and the address is
    /// given back once resolvers have let it go (`given_back_at`).
    pub ending: Option<Timestamp>,
    /// When a pass over the team's names first finished that read the edge as it stands (`revision`) and none of them
    /// belonging at the address (`has_names`): none that Weft publishes is there since. Forgotten as the edge changes.
    pub names_left: Option<Timestamp>,
}

impl EdgeRecord {
    /// Whether the edge names `server`, as holder or standby: such a server passes the team's requests, and is not
    /// destroyed.
    pub fn names(&self, server: &ServerId) -> bool {
        self.holder.as_ref() == Some(server) || self.standby.as_ref() == Some(server)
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
            |at| format!("at {}", at.iso8601()),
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

/// How long a holder whose agent does not call keeps the address while its router answers and another server could take
/// it: it passes visitors on by the last routing table it fetched, which is as old.
pub const QUIET_HOLDER_KEEPS: Duration = Duration::from_secs(5 * 60);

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
/// reaches it; and each the edge names, whatever became of it. `servers` are to be read before `edge`: read after it,
/// one that took the address in between and then left the pool would seem to have no part while the address is routed to
/// it (`EdgeAddressToldMC.must-fail-edgefirst`).
pub fn with_a_part(edge: &EdgeRecord, servers: &[ServerRecord], made: &[CloudServer]) -> BTreeSet<ServerId> {
    let region = region_of(edge.region.as_deref(), edge.holder.as_ref(), made);
    let may = |server: &&ServerRecord| {
        let row = made.iter().find(|m| m.id == server.id && m.kind == edge.cloud);
        let made_in = row.map(|m| m.region.as_str());
        edge.names(&server.id) || may_hold(server, made_in, edge.cloud, region).is_ok()
    };
    servers.iter().filter(may).map(|server| server.id.clone()).collect()
}

/// The fit servers in placement's order: most free memory first, then by id.
pub fn by_headroom(mut fit: Vec<ServerCapacity>) -> Vec<ServerId> {
    fit.sort_by(|a, b| b.free_mb().cmp(&a.free_mb()).then_with(|| a.id.cmp(&b.id)));
    fit.into_iter().map(|server| server.id).collect()
}

/// A team's servers as edge mode sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortedOut {
    /// Those that can hold the address, in placement's order.
    pub fit: Vec<ServerId>,
    /// Those that could but for their agent, which has not called for a minute, in the same order.
    pub quiet: Vec<ServerId>,
    /// Why each that is not fit cannot, the quiet ones too.
    pub unfit: BTreeMap<ServerId, Unfit>,
}

/// The team's servers for an address made in `region` of an account of `cloud` in which Weft made `made`, `placements`
/// saying what each has set aside.
pub fn sort_out(
    servers: &[ServerRecord],
    placements: &[Placement],
    made: &[CloudServer],
    cloud: CloudKind,
    region: Option<&str>,
    now: Timestamp,
) -> SortedOut {
    let fits = |server: &ServerRecord| {
        let row = made.iter().find(|m| m.id == server.id);
        let made_in = row.map(|m| m.region.as_str());
        // Before its agent and its router: one whose agent alone is quiet lacks nothing else.
        may_hold(server, made_in, cloud, region)?;
        if row.is_some_and(|m| m.machine.is_none()) {
            return Err(Unfit::NotSaidYet);
        }
        fitness(server, made_in, cloud, region, now)
    };
    let unfit: BTreeMap<ServerId, Unfit> =
        servers.iter().filter_map(|s| fits(s).err().map(|why| (s.id.clone(), why))).collect();
    let all = by_headroom(capacities(servers, placements, None, now));
    let which = |why: Option<Unfit>| {
        all.iter().filter(|s| unfit.get(*s).copied() == why).cloned().collect::<Vec<ServerId>>()
    };
    let (fit, quiet) = (which(None), which(Some(Unfit::Offline)));
    SortedOut { fit, quiet, unfit }
}

/// The servers whose routers a pass asks before it chooses, all of them quiet: none while the holder is fit. The
/// holder, until its agent has been quiet for `QUIET_HOLDER_KEEPS` (`long_quiet`). With no server fit every one, however
/// long it has been quiet, as it is most likely the control plane that no agent reaches.
pub fn to_ask(holder: Option<&ServerId>, long_quiet: bool, sorted: &SortedOut) -> Vec<ServerId> {
    if sorted.fit.is_empty() {
        return sorted.quiet.clone();
    }
    holder.filter(|h| !long_quiet && sorted.quiet.contains(h)).cloned().into_iter().collect()
}

/// The holder and the standby a pass writes (the model's `Chosen`), `answering` being the quiet servers that were asked
/// (`to_ask`) and whose router answered. The record's holder stays while it is fit or answers. Else the first there is of
/// the record's standby and the fit servers takes the address, then of its standby and those that answer. The record's
/// standby stays while it is fit and not the holder, else the next fit server stands by. Both lists are in placement's
/// order.
pub fn choose(
    holder: Option<&ServerId>,
    standby: Option<&ServerId>,
    fit: &[ServerId],
    answering: &[ServerId],
) -> (Option<ServerId>, Option<ServerId>) {
    let kept = |server: Option<&ServerId>, among: &[ServerId]| server.filter(|s| among.contains(s)).cloned();
    let taker = |among: &[ServerId]| kept(standby, among).or_else(|| among.first().cloned());
    let new_holder = kept(holder, fit)
        .or_else(|| kept(holder, answering))
        .or_else(|| taker(fit))
        .or_else(|| taker(answering));
    let new_standby = kept(standby, fit)
        .filter(|s| Some(s) != new_holder.as_ref())
        .or_else(|| fit.iter().find(|s| Some(*s) != new_holder.as_ref()).cloned());
    (new_holder, new_standby)
}

/// The activity log's words for edge mode turned on at `address`.
pub fn turned_on(address: IpAddr, holder: &ServerId, standby: Option<&ServerId>) -> (String, String) {
    (
        format!("edge mode is on: every app answers at {address}, held by {holder}"),
        standby.map_or_else(
            || "nothing stands by yet".to_owned(),
            |standby| format!("{standby} stands by to take it"),
        ),
    )
}

/// The activity log's words for a pass that changed the holder or the standby, from `before` to the new pair, with
/// why each server left (`unfit`, by server). None when nothing changed.
pub fn changed(
    before: &EdgeRecord,
    holder: Option<&ServerId>,
    standby: Option<&ServerId>,
    unfit: &dyn Fn(&ServerId) -> Option<Unfit>,
) -> Option<(String, String)> {
    let address = before.address;
    let left = |server: &ServerId| {
        unfit(server).map_or_else(|| format!("{server} left the edge"), |u| u.why(server))
    };
    if before.holder.as_ref() != holder {
        let what = match (holder, before.holder.as_ref()) {
            (Some(new), Some(old)) => {
                format!("{new} took the edge address {address} from {old}: {}", left(old))
            }
            (Some(new), None) => format!("{new} took the edge address {address}"),
            (None, Some(old)) => format!("no server can take the edge address {address}: {}", left(old)),
            (None, None) => return None,
        };
        let why = match (holder, standby) {
            (None, _) => "each name points at its own server until one can".to_owned(),
            (Some(_), None) => "nothing stands by".to_owned(),
            (Some(_), Some(s)) => format!("{s} stands by"),
        };
        return Some((what, why));
    }
    if before.standby.as_ref() == standby {
        return None;
    }
    let why = before.standby.as_ref().map_or_else(|| "nothing stood by".to_owned(), left);
    let what = standby.map_or_else(
        || format!("nothing stands by for the edge address {address}"),
        |s| format!("{s} stands by for the edge address {address}"),
    );
    Some((what, why))
}

/// The activity log's words for a provider that answered that it does not route the address to the server that holds it.
/// `what` is the same each time it says so, whatever `error` does.
pub fn not_routed(edge: &EdgeRecord, holder: &ServerId, error: &dyn std::fmt::Display) -> (String, String) {
    let (kind, address) = (edge.cloud.as_str(), edge.address);
    (
        format!("{kind} refuses to route the edge address {address} to {holder}"),
        format!(
            "{error}. Every app's name points at that address: put it right in {kind}, or turn edge mode off with \
             `weft edge disable`, and each app answers at its own server's address"
        ),
    )
}

/// The activity log's words for edge mode turned off.
pub fn turned_off(address: IpAddr) -> (String, String) {
    (
        format!("edge mode is off: {address} is given back"),
        "each app answers at its own server's address again".to_owned(),
    )
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
