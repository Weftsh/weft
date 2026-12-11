//! A production spread from its home (decision 0178): this server runs its web processes alone, for visitors, and
//! leaves its crons, workers, background jobs, one-off commands and release command to its home. The routing table
//! marks each of the production's routes here with `spread_from`, the home's id.

use std::collections::BTreeSet;

use weft_application::WantedProcess;
use weft_contracts::{RoutingTable, Upstreams};

use super::Apps;

/// The apps (`<project>/<revision>`) this server runs as spreads of a home elsewhere.
pub(crate) fn spread_here(table: &RoutingTable) -> BTreeSet<String> {
    table
        .every_route()
        .filter(|route| route.spread_from.is_some())
        .map(|route| Upstreams::key(&route.project, &route.revision))
        .collect()
}

/// Whether `table` has this server run `project`'s `revision` as a spread.
pub(crate) fn is_spread(table: Option<&RoutingTable>, project: &str, revision: &str) -> bool {
    table.is_some_and(|table| spread_here(table).contains(&Upstreams::key(project, revision)))
}

/// `wanted` with no process of a spread but its web ones.
pub(super) fn web_alone(wanted: &mut Vec<WantedProcess>, spreads: &BTreeSet<String>) {
    wanted.retain(|wanted| {
        wanted.is_web() || !spreads.contains(&Upstreams::key(&wanted.project, &wanted.revision))
    });
}

impl Apps {
    /// Whether a replica of `project`'s `revision` listens here, and the router has been told where.
    pub(crate) fn listens(&self, project: &str, revision: &str) -> bool {
        let key = Upstreams::key(project, revision);
        let down = self.down().clone();
        self.listening().iter().any(|(id, (of, _))| *of == key && !down.contains(id))
    }
}

#[cfg(test)]
#[path = "spreads_tests.rs"]
mod tests;
