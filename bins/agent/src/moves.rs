//! The agent's part in moving apps between servers (decision 0071). Each route of a moving app says this server's
//! part: an app arriving is built here (from the team's bucket, or again from its commit) but not run; one leaving
//! is let go of by the router, then stopped; one that arrived runs; one that left is forwarded by the router and runs
//! nothing here. With every claim the agent says how far it has got with each move, from what it sees now, until
//! the routing table moves on.

use std::collections::{BTreeMap, BTreeSet};

use weft_contracts::{MoveReached, MoveReport, RouteMove, RoutingTable, Upstreams};

/// What this server has of one app (`<project>/<revision>`), as far as a move asks.
pub(crate) trait Here {
    /// Its build is here, ready to run.
    fn built(&self, key: &str) -> bool;
    /// Nothing of it runs here, and the router beside the agent sends it nothing.
    fn stopped(&self, key: &str) -> bool;
    /// It runs here: its web process listens (or it has none and its processes run, or it has no process at all and
    /// its files are here), or it is frozen.
    fn running(&self, key: &str) -> bool;
}

/// The apps (`<project>/<revision>`) a move keeps from running here: arriving, leaving or gone.
pub(crate) fn held_back(table: &RoutingTable) -> BTreeSet<String> {
    table
        .every_route()
        .filter(|route| route.moving.as_ref().is_some_and(|part| !part.runs_here()))
        .map(|route| Upstreams::key(&route.project, &route.revision))
        .collect()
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
            keys.iter()
                .all(|key| has_reached(here, reached, key))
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
