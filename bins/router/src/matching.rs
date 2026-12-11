//! Which app a request is for (its route in routes.json) and which of its replicas it is sent to (upstreams.json).

use std::sync::{Arc, PoisonError};

use weft_contracts::{HostRoute, Upstreams};

use super::RouterState;
use crate::firewall::{Guard, Loaded};
use crate::load::{InFlight, Matched};

impl RouterState {
    /// The route for `host` from the newest routes.json, with its project's firewall if it has one, and, when this
    /// server serves it (decision 0071), the request counted as matched to its app until it is sent on (decision
    /// 0035): read under the table's lock, so a load report sees one or the other. A private project's names are
    /// matched only for this server's own requests (`ours`: its crons and jobs), never a visitor's (decision 0167).
    /// A name the table lacks is looked for again in a change another request is reading, waited for: the contents
    /// before it lack the names it adds, and would tell those who ask just after a first deploy "No app is deployed".
    pub(crate) fn match_route(
        &self,
        host: &str,
        ours: bool,
    ) -> Option<(HostRoute, Option<Matched>, Option<Arc<Guard>>)> {
        let find = |table: &Loaded| {
            let mut routes = table.routes.iter().chain(table.private.iter().filter(|_| ours));
            let route = routes.find(|r| r.host.eq_ignore_ascii_case(host)).cloned()?;
            let guard = table.guard(&route.project);
            let matched = crate::moving::served_here(&route)
                .then(|| self.load.matching(&Upstreams::key(&route.project, &route.revision)));
            Some((route, matched, guard))
        };
        let path = self.data_dir.join("routes.json");
        find(&self.routes.current(&path)).or_else(|| find(&self.routes.fresh(&path)))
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
