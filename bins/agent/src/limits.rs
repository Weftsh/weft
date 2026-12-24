//! What each app's processes are held to (`AppLimits`): production's limits when any route to the app is
//! production's, preview's otherwise, as the routing table last said (or the build job, for a fresh build
//! not routed yet). A preview promoted to production is raised to production's limits in place. Limits are
//! never lowered while a process runs, since less memory than it uses would stop it: a revision that stops
//! being production's gets preview's limits the next time it starts. Before the agent has looked at its table once,
//! the one the agent before it wrote last says which apps are production's (a wake may come first), and is no word of
//! what their processes run with: the first look raises them all.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use weft_contracts::{RouteEnvironment, RoutingTable, Upstreams};
use weft_domain::{AppLimits, EnvTarget};

#[derive(Default)]
pub(crate) struct Held {
    /// Each app's environment, as the table last followed or its build job said.
    now: Mutex<BTreeMap<String, EnvTarget>>,
    /// Production's apps in the table read as the agent started, until the first one followed.
    at_start: Mutex<BTreeSet<String>>,
}

impl Held {
    /// What an agent that starts takes from `table`, the last one written here.
    pub(crate) fn at_start(table: &RoutingTable) -> Self {
        let production =
            table.every_route().filter(|route| route.environment == RouteEnvironment::Production);
        let keys = production.map(|route| Upstreams::key(&route.project, &route.revision)).collect();
        Self { now: Mutex::default(), at_start: Mutex::new(keys) }
    }

    /// The limits a process of `key` (`<project>/<revision>`) starts with.
    pub(crate) fn limits(&self, key: &str) -> AppLimits {
        let environment = self.now.lock().unwrap_or_else(PoisonError::into_inner).get(key).copied();
        let at_start = || {
            let production = self.at_start.lock().unwrap_or_else(PoisonError::into_inner).contains(key);
            if production { EnvTarget::Production } else { EnvTarget::Preview }
        };
        AppLimits::for_environment(environment.unwrap_or_else(at_start))
    }

    /// A fresh build's environment, until the routing table says otherwise.
    pub(crate) fn launched(&self, key: String, production: bool) {
        let environment = if production { EnvTarget::Production } else { EnvTarget::Preview };
        self.now.lock().unwrap_or_else(PoisonError::into_inner).insert(key, environment);
    }

    /// Takes each routed app's environment from `table`, forgetting apps no longer routed, and returns the
    /// apps now production's that were not before: their running processes are to be raised. One of `routed` that no
    /// route names is being built here, and keeps the environment its job gave it.
    pub(crate) fn follow(&self, table: &RoutingTable, routed: &BTreeSet<String>) -> BTreeSet<String> {
        let mut held = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        let named: BTreeSet<String> =
            table.every_route().map(|route| Upstreams::key(&route.project, &route.revision)).collect();
        let as_launched = |key: &String| held.get(key).copied().filter(|_| !named.contains(key));
        let now: BTreeMap<String, EnvTarget> = routed
            .iter()
            .map(|key| (key.clone(), as_launched(key).unwrap_or_else(|| environment_of(table, key))))
            .collect();
        let raised = now
            .iter()
            .filter(|(key, environment)| {
                **environment == EnvTarget::Production && held.get(*key) != Some(&EnvTarget::Production)
            })
            .map(|(key, _)| key.clone())
            .collect();
        *held = now;
        self.at_start.lock().unwrap_or_else(PoisonError::into_inner).clear();
        raised
    }
}

/// The app's environment: production when any route to it is production's.
pub(crate) fn environment_of(table: &RoutingTable, key: &str) -> EnvTarget {
    let production = table.every_route().any(|route| {
        Upstreams::key(&route.project, &route.revision) == key
            && route.environment == RouteEnvironment::Production
    });
    if production { EnvTarget::Production } else { EnvTarget::Preview }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
