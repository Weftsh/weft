//! What the router knows: the routing table the agent wrote (`<data>/routes.json`, reloaded when it changes)
//! and each build's compiled routes (`<data>/builds/<project>/<revision>.deploy.json`, cached).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use weft_contracts::{HostRoute, RoutingTable};
use weft_domain::{DeploySpec, RouteTable};

use crate::files::Site;

/// A build's routes, compiled once.
#[derive(Debug)]
pub(crate) struct Compiled {
    pub(crate) spec: DeploySpec,
    pub(crate) table: RouteTable,
}

#[derive(Debug, Default)]
struct Loaded {
    modified: Option<SystemTime>,
    by_host: HashMap<String, HostRoute>,
}

#[derive(Debug)]
pub struct RouterState {
    data_dir: PathBuf,
    routes: Mutex<Loaded>,
    compiled: Mutex<HashMap<String, Arc<Compiled>>>,
}

impl RouterState {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self { data_dir: data_dir.into(), routes: Mutex::default(), compiled: Mutex::default() }
    }

    /// The route for `host`, from the newest routes.json. A table that cannot be read keeps the last good one.
    pub(crate) fn route_for(&self, host: &str) -> Option<HostRoute> {
        let path = self.data_dir.join("routes.json");
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut loaded = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        if modified.is_some() && modified != loaded.modified {
            let table = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<RoutingTable>(&bytes).ok());
            if let Some(table) = table {
                loaded.by_host = table.routes.into_iter().map(|r| (r.host.to_ascii_lowercase(), r)).collect();
                loaded.modified = modified;
            }
        }
        loaded.by_host.get(host).cloned()
    }

    pub(crate) fn compiled(&self, route: &HostRoute) -> Result<Arc<Compiled>, String> {
        let key = format!("{}/{}", route.project, route.revision);
        if let Some(found) = self.compiled.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return Ok(Arc::clone(found));
        }
        let path = self.builds(route).join(format!("{}.deploy.json", route.revision));
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let spec: DeploySpec =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let table = RouteTable::compile(&spec).map_err(|e| e.to_string())?;
        let compiled = Arc::new(Compiled { spec, table });
        self.compiled.lock().unwrap_or_else(PoisonError::into_inner).insert(key, Arc::clone(&compiled));
        Ok(compiled)
    }

    /// The files a build serves: its output directory, or the checkout itself.
    pub(crate) fn site(&self, route: &HostRoute, spec: &DeploySpec) -> Site {
        let checkout = self.builds(route).join(&route.revision);
        let clean_urls = spec.url_style.clean_urls;
        match &spec.build.output_directory {
            Some(dir)
                if Path::new(dir).components().all(|c| matches!(c, std::path::Component::Normal(_))) =>
            {
                Site { root: checkout.join(dir), clean_urls, checkout: false }
            }
            _ => Site { root: checkout, clean_urls, checkout: true },
        }
    }

    fn builds(&self, route: &HostRoute) -> PathBuf {
        self.data_dir.join("builds").join(&route.project)
    }
}
