//! Which app a request is for (its route in routes.json) and which of its replicas it is sent to (upstreams.json).

use std::sync::{Arc, PoisonError};

use weft_contracts::{HostRoute, RouteMove, RoutingTable, Upstreams};

use super::RouterState;
use crate::firewall::{Guard, Loaded};
use crate::load::{InFlight, Matched};
use crate::peers::Peer;
use crate::stopped::Unrouted;

/// A request's route, the request counted as matched to its app where this server serves it, its project's firewall, and
/// the servers its route names.
type Match = (HostRoute, Option<Matched>, Option<Arc<Guard>>, Vec<Peer>);

/// The servers `route` of `table` names: the one its app moved to, or those its app is spread across.
fn named(table: &RoutingTable, route: &HostRoute) -> Vec<Peer> {
    match route.moving {
        Some(RouteMove::Forwarding { to, .. }) => vec![Peer::of(table, to)],
        _ => route.servers.iter().map(|server| Peer::of(table, server.address)).collect(),
    }
}

impl RouterState {
    /// The route for `host` from the newest routes.json, with its project's firewall if it has one, and, when this
    /// server serves it (decision 0071), the request counted as matched to its app until it is sent on (decision
    /// 0035): read under the table's lock, so a load report sees one or the other. A private project's names are
    /// matched only for this server's own requests and apps' calls (`private`: `firewall::may_be_private`), never a
    /// visitor's (decision 0167).
    /// A name the table lacks is looked for again in a change another request is reading, waited for: the contents
    /// before it lack the names it adds, and would tell those who ask just after a first deploy "No app is deployed".
    /// With no route, what the same table says of the name instead: that its app is stopped, or the pass it has for it,
    /// which may have changed since the request was looked at for one (`edge::to_pass`), as when the app's move ended
    /// (`specs/tla/EdgeLooks.tla`).
    pub(crate) fn match_route(&self, host: &str, private: bool) -> Result<Match, Unrouted> {
        let find = |table: &Loaded| {
            let unseen = || table.private.iter().find(|r| private && r.host.eq_ignore_ascii_case(host));
            let route = crate::edge::route_or_pass(table, host)
                .or_else(|pass| unseen().ok_or_else(|| Unrouted::of(table, host, pass)));
            let route = route?.clone();
            let guard = table.guard(&route.project);
            let matched = crate::moving::served_here(&route)
                .then(|| self.load.matching(&Upstreams::key(&route.project, &route.revision)));
            let named = named(table, &route);
            Ok((route, matched, guard, named))
        };
        let path = self.data_dir.join("routes.json");
        find(&self.routes.current(&path)).or_else(|_| find(&self.routes.fresh(&path)))
    }

    /// Whether upstreams.json, as read now, names a replica of the app serving `route`.
    pub(crate) fn has_replica(&self, route: &HostRoute) -> bool {
        let known = self.upstreams.fresh(&self.data_dir.join("upstreams.json"));
        let replicas = known.upstreams.get(&Upstreams::key(&route.project, &route.revision));
        replicas.is_some_and(|replicas| !replicas.is_empty())
    }

    /// Whether the agent stopped the app serving `route` for filling its server's disk (decision 0185), as the
    /// newest upstreams.json says: nothing wakes it until a deploy.
    pub(crate) fn filled_disk(&self, route: &HostRoute) -> bool {
        let known = self.upstreams.fresh(&self.data_dir.join("upstreams.json"));
        known.filled_disk.contains(&Upstreams::key(&route.project, &route.revision))
    }

    /// The healthy replica of the app serving `route` with the fewest requests in flight, from the newest
    /// upstreams.json, held as busy until the guard is dropped; none while it starts. Chosen and counted while
    /// `choosing` is held, from the upstreams as last read (a change is read before, outside it), so a load report
    /// sees the request in flight or upstreams read after it. A change another request is reading is waited for
    /// (a small file's read): the contents before it can name a replica already stopped, as when an app froze, and
    /// the requests a wake lets go together look at the change at once.
    pub(crate) fn send_to_replica(&self, route: &HostRoute, matched: &Matched) -> Option<(String, InFlight)> {
        self.upstreams.fresh(&self.data_dir.join("upstreams.json"));
        let _choosing = self.choosing.lock().unwrap_or_else(PoisonError::into_inner);
        let known = self.upstreams.held();
        let addresses = known.upstreams.get(&Upstreams::key(&route.project, &route.revision));
        self.load.send(matched, addresses.map_or(&[][..], Vec::as_slice))
    }
}
