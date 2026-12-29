//! How much memory an app gets on a server (decision 0257), as the control plane says it to the agent: on each of the
//! app's routes and on its build job. A figure of 0 is one not said, so it is never a figure anybody has in hand.

use std::num::NonZeroU64;

use serde::{Deserialize, Deserializer};

use crate::{HostRoute, RouteEnvironment, RouteMove, RoutingTable};

/// Reads `memory_mb`, of a route and of a build job alike: 0 as not said, rather than refuse the table or the job.
pub(crate) fn said<'de, D: Deserializer<'de>>(from: D) -> Result<Option<NonZeroU64>, D::Error> {
    Ok(Option::<u64>::deserialize(from)?.and_then(NonZeroU64::new))
}

impl RoutingTable {
    /// The megabytes this server holds each process of `project`'s `revision` to, from all the routes that name it:
    /// production's figure where a production route has one, also when it is the smaller, else that of its other routes;
    /// the larger, should two alike differ. A route this server only passes on says nothing, since nothing of it runs
    /// here. `None` where no route says.
    pub fn memory_of(&self, project: &str, revision: &str) -> Option<NonZeroU64> {
        let names_it = |route: &&HostRoute| route.project == project && route.revision == revision;
        let passed_on = |route: &&HostRoute| matches!(route.moving, Some(RouteMove::Forwarding { .. }));
        self.every_route()
            .filter(names_it)
            .filter(|route| !passed_on(route))
            .filter_map(|route| Some((route.environment == RouteEnvironment::Production, route.memory_mb?)))
            .max()
            .map(|(_, figure)| figure)
    }

    /// Whether `project`'s `revision` runs as production, so that production's memory is what it is held to and what gives
    /// it more: also at a preview's address alone, as its branch's newest build after a rollback. `None` where no route
    /// names it: the table cannot tell then.
    pub fn runs_as_production(&self, project: &str, revision: &str) -> Option<bool> {
        self.every_route()
            .filter(|route| route.project == project && route.revision == revision)
            .map(|route| route.runs_as_production || route.environment == RouteEnvironment::Production)
            .max()
    }
}

#[cfg(test)]
#[path = "agent_memory_tests.rs"]
mod tests;
