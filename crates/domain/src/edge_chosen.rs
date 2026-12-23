//! Which server a pass over a team's edge gives the address to, and which stands by (decision 0086, the model's `Chosen`
//! in `specs/tla/EdgeAddress.tla`): of those that can take it, the ones whose agent says that their router passes for it
//! come first.

use core::net::IpAddr;
use std::collections::BTreeMap;
use std::time::Duration;

use crate::cloud::{CloudKind, CloudServer};
use crate::edge::{Unfit, fitness, may_hold};
use crate::ids::ServerId;
use crate::placement::{Placement, ServerCapacity, capacities};
use crate::server::ServerRecord;
use crate::time::Timestamp;

/// How long a holder whose agent does not call keeps the address while its router answers and another server could take
/// it: it passes visitors on by the last routing table it fetched, which is as old.
pub const QUIET_HOLDER_KEEPS: Duration = Duration::from_secs(5 * 60);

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

/// The servers whose agent said last that its router serves by a table with a part in the edge at `address` (the model's
/// `Told`). One that says nothing, as an agent from before it was said does, is not known to have it.
pub fn told(servers: &[ServerRecord], address: IpAddr) -> Vec<ServerId> {
    servers.iter().filter(|s| s.edge_address == Some(address)).map(|s| s.id.clone()).collect()
}

/// The servers whose routers a pass asks before it chooses, all of them quiet: none while the holder is fit. The
/// holder, until its agent has been quiet for `QUIET_HOLDER_KEEPS` (`long_quiet`) and a fit server that is `told` can
/// take the address. With no server fit every one, however long it has been quiet, as it is most likely the control
/// plane that no agent reaches.
pub fn to_ask(
    holder: Option<&ServerId>,
    long_quiet: bool,
    sorted: &SortedOut,
    told: &[ServerId],
) -> Vec<ServerId> {
    if sorted.fit.is_empty() {
        return sorted.quiet.clone();
    }
    let gives_up = long_quiet && sorted.fit.iter().any(|s| told.contains(s));
    holder.filter(|h| !gives_up && sorted.quiet.contains(h)).cloned().into_iter().collect()
}

/// What a pass weighs besides the record, each list in placement's order.
#[derive(Debug, Clone, Copy, Default)]
pub struct Weighed<'a> {
    pub fit: &'a [ServerId],
    /// The quiet servers that were asked (`to_ask`) and whose router answered.
    pub answering: &'a [ServerId],
    /// Those known to have their part in the edge (`told`), whatever else is so of them.
    pub told: &'a [ServerId],
    /// Whether the holder's agent has been quiet for `QUIET_HOLDER_KEEPS`.
    pub long_quiet: bool,
}

/// The holder and the standby a pass writes (the model's `Chosen`). The record's holder stays while it is fit. While it
/// only answers it stays too, until it was quiet for too long and a server that is told can take the address; with no
/// server fit, one that is told itself stays. Else a fit server takes the address, and with none fit one that answers:
/// of those that are told, or of all where none is, the record's standby or else the first. The record's standby stays
/// while it is fit and not the holder, told or not; else another fit server stands by, chosen in the same way.
pub fn choose(
    holder: Option<&ServerId>,
    standby: Option<&ServerId>,
    weighed: Weighed<'_>,
) -> (Option<ServerId>, Option<ServerId>) {
    let Weighed { fit, answering, told, long_quiet } = weighed;
    let able = if fit.is_empty() { answering } else { fit };
    let taker = |among: &[ServerId], but: Option<&ServerId>| {
        let others = || among.iter().filter(|s| Some(*s) != but);
        let any_told = others().any(|s| told.contains(s));
        let best = || others().filter(|s| !any_told || told.contains(s));
        best().find(|s| Some(*s) == standby).or_else(|| best().next()).cloned()
    };
    let keeps = |h: &ServerId| {
        let another_told = || able.iter().any(|s| s != h && told.contains(s));
        let has_part = fit.is_empty() && told.contains(h);
        fit.contains(h) || answering.contains(h) && (!long_quiet || has_part || !another_told())
    };
    let new_holder = holder.filter(|h| keeps(h)).cloned().or_else(|| taker(able, None));
    let stays = standby.filter(|s| fit.contains(s) && Some(*s) != new_holder.as_ref());
    let new_standby = stays.cloned().or_else(|| taker(fit, new_holder.as_ref()));
    (new_holder, new_standby)
}
