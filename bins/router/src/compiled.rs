//! Each build's routes, read and compiled once, and let go of once no route names its revision. A router serves for weeks
//! and every push is a revision: the routes of each one ever served stayed in its memory until it stopped.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use weft_contracts::{HostRoute, Upstreams};
use weft_domain::{DeploySpec, OutputRoutes, RouteTable};

use crate::firewall::Loaded;

/// A build's routes, compiled once.
#[derive(Debug)]
pub(crate) struct Compiled {
    pub(crate) spec: DeploySpec,
    pub(crate) table: RouteTable,
    /// A build that left `.vercel/output`: its own routes, which answer in place of `table`.
    pub(crate) output: Option<OutputRoutes>,
}

/// The builds compiled so far, by their revisions' keys.
#[derive(Debug, Default)]
pub(crate) struct CompiledBuilds(Mutex<HashMap<String, Arc<Compiled>>>);

impl CompiledBuilds {
    /// The routes of `route`'s build, whose deploy the agent left in `builds`, its project's folder. As one more is
    /// compiled, those `newest`, the routing table, no longer names go: a request still being answered holds its own,
    /// and a revision routed again is read again. `forget` is told what the table names, for what else is kept of a
    /// revision to go with its routes.
    pub(crate) fn of(
        &self,
        builds: &Path,
        route: &HostRoute,
        newest: impl FnOnce() -> Arc<Loaded>,
        forget: impl FnOnce(&HashSet<String>),
    ) -> Result<Arc<Compiled>, String> {
        let key = Upstreams::key(&route.project, &route.revision);
        if let Some(found) = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return Ok(Arc::clone(found));
        }
        let compiled = Arc::new(read(builds, route, &key)?);
        let table = newest();
        let named: HashSet<String> =
            table.every_route().map(|route| Upstreams::key(&route.project, &route.revision)).collect();
        forget(&named);
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|revision, _| named.contains(revision));
        kept.insert(key, Arc::clone(&compiled));
        Ok(compiled)
    }
}

fn read(builds: &Path, route: &HostRoute, key: &str) -> Result<Compiled, String> {
    let path = builds.join(format!("{}.deploy.json", route.revision));
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let spec: DeploySpec = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let env = crate::route_vars::read(builds, &route.revision);
    let table = RouteTable::compile_with(&spec, &env).map_err(|e| e.to_string())?;
    let output = spec.output.as_ref().map(|output| {
        let (routes, skipped) = output.compile_with(&env);
        for route in skipped {
            eprintln!("{key}: a route in .vercel/output/config.json is left out: {route}");
        }
        routes
    });
    Ok(Compiled { spec, table, output })
}

#[cfg(test)]
#[path = "compiled_tests.rs"]
mod tests;
