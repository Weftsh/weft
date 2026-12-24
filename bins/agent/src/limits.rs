//! What each app's processes are held to (`AppLimits`): production's limits when any route to the app is production's,
//! a preview's otherwise, with the memory its routes name (decision 0257), as the routing table last said, or the build
//! job for a fresh build no table names yet. An agent that starts takes the table the one before it wrote last, since a
//! wake may come before its first turn.
//!
//! A process that starts gets what its app is to have then. One that runs is compared at every turn with what the
//! runtime says it is held to, so nothing is remembered of it here and the next agent goes on where this one stopped:
//! it is raised at once, and given less memory only while it uses clearly less than that, or the kernel would stop it
//! (`Raise` and `Lower` in `specs/tla/AppMemory.tla`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use weft_application::WantedProcess;
use weft_contracts::{RouteEnvironment, RoutingTable, Upstreams};
use weft_domain::{AppLimits, EnvTarget};
use weft_ports::HeldTo;

use super::Apps;

#[derive(Default)]
pub(crate) struct Held {
    /// What each app is to be held to, as the table last followed or its build job said.
    now: Mutex<BTreeMap<String, AppLimits>>,
}

impl Held {
    /// What an agent that starts takes from `table`, the last one written here.
    pub(crate) fn at_start(table: &RoutingTable) -> Self {
        Self { now: Mutex::new(said_by(table)) }
    }

    /// The limits a process of `key` (`<project>/<revision>`) starts with.
    pub(crate) fn limits(&self, key: &str) -> AppLimits {
        let now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.get(key).copied().unwrap_or(AppLimits::for_environment(EnvTarget::Preview))
    }

    /// What a fresh build's job says, until a routing table names it.
    pub(crate) fn launched(&self, key: String, limits: AppLimits) {
        self.now.lock().unwrap_or_else(PoisonError::into_inner).insert(key, limits);
    }

    /// Takes each routed app's limits from `table`, forgetting apps no longer routed. One of `routed` that no route
    /// names is being built here, and keeps what its job gave it.
    pub(crate) fn follow(&self, table: &RoutingTable, routed: &BTreeSet<String>) {
        let mut held = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|key, _| routed.contains(key));
        held.extend(said_by(table));
    }
}

impl Apps {
    /// Holds each of the `running` processes to what its app is to have now. What could not be set, for the log: it is
    /// tried again at the next turn.
    pub(super) fn hold<'a>(&self, running: impl Iterator<Item = &'a WantedProcess>) -> Vec<String> {
        let step = |process: &WantedProcess| {
            let due = self.held.limits(&Upstreams::key(&process.project, &process.revision));
            // A runtime that cannot tell is asked for nothing: a smaller limit could stop the process.
            let limits = next(self.runtime.held_to(&process.id)?, due)?;
            self.runtime.limit(&process.id, limits).err().map(|e| e.to_string())
        };
        running.filter_map(step).collect()
    }
}

/// What a running process gets now that its app is `due` that much; `None` when it has it, or keeps what it has.
fn next(held: HeldTo, due: AppLimits) -> Option<AppLimits> {
    let now = held.limits;
    // A tenth is left for what it takes while the limit is on its way.
    let fits = held.used_mb.saturating_mul(10) < due.memory_mb.saturating_mul(9);
    let memory_mb = if due.memory_mb > now.memory_mb || fits { due.memory_mb } else { now.memory_mb };
    let (cpu_millis, pids) = (now.cpu_millis.max(due.cpu_millis), now.pids.max(due.pids));
    let next = AppLimits { memory_mb, cpu_millis, pids };
    (next != now).then_some(next)
}

/// What `table` has each app it routes held to.
fn said_by(table: &RoutingTable) -> BTreeMap<String, AppLimits> {
    let said = table.every_route().map(|route| {
        let key = Upstreams::key(&route.project, &route.revision);
        let memory = table.memory_of(&route.project, &route.revision);
        let limits = AppLimits::with_memory(environment_of(table, &key), memory);
        (key, limits)
    });
    said.collect()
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
