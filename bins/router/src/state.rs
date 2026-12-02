//! What the router knows, all of it from files the agent writes: the routing table (`<data>/routes.json`),
//! where each app listens (`<data>/upstreams.json`), both reloaded when they change, and each build's
//! compiled routes (`<data>/builds/<project>/<revision>.deploy.json`, cached).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::de::DeserializeOwned;
use weft_adapter_crypto::RandomTokens;
use weft_contracts::{HostRoute, PreviewSignIn, RoutingTable, Upstreams};
use weft_domain::Timestamp;
use weft_domain::{DeploySpec, RouteTable};
use weft_ports::{Clock, Tokens};

use crate::files::Site;
use crate::proxy::{AppClient, client};

/// The wall clock.
#[derive(Debug, Clone, Copy)]
struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        Timestamp::from_millis(u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
    }
}

/// A build's routes, compiled once.
#[derive(Debug)]
pub(crate) struct Compiled {
    pub(crate) spec: DeploySpec,
    pub(crate) table: RouteTable,
}

/// A JSON file the agent rewrites, read again whenever its modification time or length changes. A file that
/// cannot be read or parsed keeps the last good contents.
#[derive(Debug, Default)]
struct Watched<T> {
    seen: Option<(SystemTime, u64)>,
    value: T,
}

impl<T: DeserializeOwned> Watched<T> {
    fn current(&mut self, path: &Path) -> &T {
        let seen = std::fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        if seen.is_some()
            && seen != self.seen
            && let Some(value) =
                std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            self.value = value;
            self.seen = seen;
        }
        &self.value
    }
}

pub struct RouterState {
    data_dir: PathBuf,
    routes: Mutex<Watched<RoutingTable>>,
    upstreams: Mutex<Watched<Upstreams>>,
    compiled: Mutex<HashMap<String, Arc<Compiled>>>,
    pub(crate) client: AppClient,
    /// `http` or `https`: how visitors reach this router.
    pub(crate) scheme: String,
    pub(crate) clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for RouterState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterState")
            .field("data_dir", &self.data_dir)
            .field("scheme", &self.scheme)
            .finish_non_exhaustive()
    }
}

impl RouterState {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            routes: Mutex::default(),
            upstreams: Mutex::default(),
            compiled: Mutex::default(),
            client: client(),
            scheme: "http".to_owned(),
            clock: Arc::new(WallClock),
        }
    }

    /// The scheme visitors reach this router with, which sign-in sends them back on.
    #[must_use]
    pub fn with_scheme(mut self, scheme: &str) -> Self {
        scheme.clone_into(&mut self.scheme);
        self
    }

    /// The same router, telling time by `clock` (tests move time instead of waiting).
    #[must_use]
    pub fn with_clock(mut self, clock: impl Clock + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// How people sign in to previews, from the newest routes.json.
    pub(crate) fn sign_in(&self) -> Option<PreviewSignIn> {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        routes.current(&self.data_dir.join("routes.json")).sign_in.clone()
    }

    /// The route for `host`, from the newest routes.json.
    pub(crate) fn route_for(&self, host: &str) -> Option<HostRoute> {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        let table = routes.current(&self.data_dir.join("routes.json"));
        table.routes.iter().find(|r| r.host.eq_ignore_ascii_case(host)).cloned()
    }

    /// Whether `token` is one of the project's bypass tokens, by its digest in the newest routes.json.
    pub(crate) fn bypass_allows(&self, project: &str, token: &str) -> bool {
        let digest = RandomTokens.digest(token);
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        let table = routes.current(&self.data_dir.join("routes.json"));
        table.bypass.iter().any(|entry| entry.project == project && entry.digest == digest)
    }

    /// Where the app serving `route` listens, from the newest upstreams.json; `None` while it starts.
    pub(crate) fn upstream_for(&self, route: &HostRoute) -> Option<String> {
        let mut upstreams = self.upstreams.lock().unwrap_or_else(PoisonError::into_inner);
        let known = upstreams.current(&self.data_dir.join("upstreams.json"));
        known.upstreams.get(&Upstreams::key(&route.project, &route.revision)).cloned()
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

    /// The files a build serves: its output directory, or the checkout itself. An app with no output
    /// directory serves no files: its checkout is its source code, and the app answers everything.
    /// Both are found in the project's root directory; a root that would leave the checkout serves nothing.
    pub(crate) fn site(&self, route: &HostRoute, spec: &DeploySpec) -> Option<Site> {
        let checkout = self.builds(route).join(&route.revision);
        let checkout = match spec.root().ok()? {
            Some(root) => checkout.join(root.as_str()),
            None => checkout,
        };
        let clean_urls = spec.url_style.clean_urls;
        match &spec.build.output_directory {
            Some(dir)
                if Path::new(dir).components().all(|c| matches!(c, std::path::Component::Normal(_))) =>
            {
                Some(Site { root: checkout.join(dir), clean_urls, checkout: false })
            }
            _ if spec.web().is_some() => None,
            _ => Some(Site { root: checkout, clean_urls, checkout: true }),
        }
    }

    fn builds(&self, route: &HostRoute) -> PathBuf {
        self.data_dir.join("builds").join(&route.project)
    }
}
