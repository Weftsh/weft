//! The agent's part in moving apps between servers (decision 0071). Each route of a moving app says this server's
//! part: an app arriving is built here (from the team's bucket, or again from its commit) but not run; one leaving
//! is let go of by the router, then stopped; one that arrived runs; one that left is forwarded by the router and runs
//! nothing here. With every claim the agent says how far it has got with each move, from what it sees now, until
//! the routing table moves on.
//!
//! A preview promoted to production is one revision with two routes, production's and the preview's, and each may
//! move while the other stays (`specs/tla/SharedMoves.tla`). The revision runs here once for both, so it runs on while
//! any route of it runs here, started again when it crashes; and the route that leaves is let go of once the router
//! holds its requests, with nothing to stop.

use std::collections::{BTreeMap, BTreeSet};

use weft_contracts::{MoveReached, MoveReport, RouteMove, RoutingTable, Upstreams};

/// What this server has of one app (`<project>/<revision>`), as far as a move asks.
pub(crate) trait Here {
    /// Its build is here, ready to run.
    fn built(&self, key: &str) -> bool;
    /// Nothing of it runs here, and the router beside the agent sends it nothing.
    fn stopped(&self, key: &str) -> bool;
    /// The router beside the agent holds the requests of the app the move `id` takes away, and sends them nowhere here.
    fn holding(&self, id: &str) -> bool;
    /// It runs here: its web process listens (or it has none and its processes run, or it has no process at all and
    /// its files are here), or it is frozen.
    fn running(&self, key: &str) -> bool;
}

/// The apps (`<project>/<revision>`) moves keep from running here: every route of them arriving, leaving or gone.
pub(crate) fn held_back(table: &RoutingTable) -> BTreeSet<String> {
    let (mut kept, mut held) = (BTreeSet::new(), BTreeSet::new());
    for route in table.every_route() {
        let runs = route.moving.as_ref().is_none_or(RouteMove::runs_here);
        let apps = if runs { &mut kept } else { &mut held };
        apps.insert(Upstreams::key(&route.project, &route.revision));
    }
    &held - &kept
}

/// Whether a move waits on this server to act, so its claims are not held: a held claim would leave the step it
/// reaches unsaid for as long as the hold.
pub(crate) fn acting(table: &RoutingTable) -> bool {
    table.every_route().any(|route| {
        matches!(
            route.moving,
            Some(RouteMove::Arriving { .. } | RouteMove::Leaving { .. } | RouteMove::Arrived { .. })
        )
    })
}

/// What to say of each move this server takes part in: a step once every app of the move has reached it here.
pub(crate) fn reports(table: &RoutingTable, here: &dyn Here) -> Vec<MoveReport> {
    let held_back = held_back(table);
    let mut moves: BTreeMap<&str, (&RouteMove, BTreeSet<String>)> = BTreeMap::new();
    for route in table.every_route() {
        if let Some(part) = &route.moving {
            let entry = moves.entry(part.id()).or_insert_with(|| (part, BTreeSet::new()));
            entry.1.insert(Upstreams::key(&route.project, &route.revision));
        }
    }
    moves
        .into_iter()
        .filter_map(|(id, (part, keys))| {
            let reached = step_of(part)?;
            // Another route's now, where one still runs it here: this move leaves that process as it is.
            let let_go = |key: &String| {
                reached == MoveReached::Stopped && !held_back.contains(key) && here.holding(id)
            };
            keys.iter()
                .all(|key| let_go(key) || has_reached(here, reached, key))
                .then(|| MoveReport { id: id.into(), reached })
        })
        .collect()
}

impl crate::Agent {
    /// How far this server has got with each move `asked` shows it (`reports`), `asked` as the control plane sent it. An
    /// app that is leaving has stopped once what stands in for a revision with no build here has too (`unbuilt`).
    pub(crate) fn moved(&self, asked: &RoutingTable) -> Vec<MoveReport> {
        let mut reached = reports(asked, &*self.apps);
        if let Some(served) = self.last_routes() {
            let here = reports(&served, &*self.apps);
            reached.retain(|step| step.reached != MoveReached::Stopped || here.contains(step));
        }
        reached
    }
}

/// The step this server's part leads to; none for forwarding, which is the router's alone, nor for a part this
/// release does not know.
const fn step_of(part: &RouteMove) -> Option<MoveReached> {
    match part {
        RouteMove::Arriving { .. } => Some(MoveReached::Staged),
        RouteMove::Leaving { .. } => Some(MoveReached::Stopped),
        RouteMove::Arrived { .. } => Some(MoveReached::Running),
        RouteMove::Forwarding { .. } | RouteMove::Unknown => None,
    }
}

/// Whether the app `key` has reached `step` here.
fn has_reached(here: &dyn Here, step: MoveReached, key: &str) -> bool {
    match step {
        MoveReached::Staged => here.built(key),
        MoveReached::Stopped => here.stopped(key),
        MoveReached::Running => here.running(key),
        MoveReached::Unknown => false,
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
