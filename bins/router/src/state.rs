//! What the router knows, all of it from files the agent writes: the routing table (`<data>/routes.json`),
//! where each app listens (`<data>/upstreams.json`), both reloaded when they change, and each build's
//! compiled routes (`<data>/builds/<project>/<revision>.deploy.json`, cached).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use weft_adapter_crypto::RandomTokens;
use weft_contracts::{HostRoute, PreviewSignIn, RouteMove, Upstreams};
use weft_domain::Timestamp;
use weft_domain::{AccessPolicy, DeploySpec, Grantee, OutputRoutes, RouteTable, TokenScope};
use weft_ports::{Clock, ImageFetcher, ImageOptimizer, Tokens};

use crate::files::Site;
use crate::firewall::{Guard, Loaded};
use crate::lifecycle::{AgentLink, Lifecycle};
use crate::load::{InFlight, Matched};
use crate::proxy::{AppClient, client};
use crate::tls::Certificates;
use crate::watched::Watched;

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
    /// A build that left `.vercel/output`: its own routes, which answer in place of `table`.
    pub(crate) output: Option<OutputRoutes>,
}

pub struct RouterState {
    data_dir: PathBuf,
    routes: Mutex<Watched<Loaded>>,
    upstreams: Mutex<Watched<Upstreams>>,
    compiled: Mutex<HashMap<String, Arc<Compiled>>>,
    pub(crate) client: AppClient,
    /// `http` or `https`: how visitors reach this router.
    pub(crate) scheme: String,
    pub(crate) clock: Arc<dyn Clock>,
    /// Freezes idle apps and wakes them through the agent; without one, apps are always on.
    pub(crate) lifecycle: Option<Arc<Lifecycle>>,
    /// How long a browser waits on a waking app before the waking page, and how long anything else waits.
    pub(crate) wake_waits: (Duration, Duration),
    /// HTTPS: the certificates it serves and issues; without them, plain HTTP only.
    pub(crate) certificates: Option<Arc<Certificates>>,
    /// Resizes images for `/_vercel/image`.
    pub(crate) images: Arc<dyn ImageOptimizer>,
    /// Fetches remote images for `/_vercel/image`.
    pub(crate) fetcher: Option<Arc<dyn crate::remote_images::FetchImages>>,
    /// Requests in flight at each app's replicas, and how busy each app was (decision 0035).
    pub(crate) load: Arc<crate::load::Load>,
    /// Gzipped copies of the builds' text files, made as they are first sent.
    pub(crate) gzipped: crate::gzip::Gzipped,
    pub(crate) meter: Arc<crate::meter::Meter>,
    /// The proxies in front of this router whose `X-Forwarded-For` names the visitor (decision 0056).
    pub(crate) trusted_proxies: Vec<weft_domain::IpNet>,
    /// Each address's count under its project's rate limit.
    pub(crate) limiter: crate::limiter::Limiter,
    /// The server's identity key, which signs who opened an app (decision 0059).
    pub(crate) identities: crate::identity::Identities,
    /// Every decision the gate made this minute, for the access log (decision 0059).
    pub(crate) access: crate::access::AccessLog,
    /// How it reaches the router an app moved to (decision 0071).
    pub(crate) forwarder: crate::forward::Forwarder,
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
        let data_dir: PathBuf = data_dir.into();
        Self {
            meter: Arc::new(crate::meter::Meter::after(crate::load::last_minutes(&data_dir))),
            data_dir,
            routes: Mutex::default(),
            upstreams: Mutex::default(),
            compiled: Mutex::default(),
            client: client(),
            scheme: "http".to_owned(),
            clock: Arc::new(WallClock),
            lifecycle: None,
            wake_waits: (crate::waking::PAGE_AFTER, crate::waking::HARD_LIMIT),
            certificates: None,
            images: Arc::new(weft_adapter_images::RasterImages),
            fetcher: None,
            load: Arc::default(),
            gzipped: crate::gzip::Gzipped::default(),
            trusted_proxies: Vec::new(),
            limiter: crate::limiter::Limiter::default(),
            identities: crate::identity::Identities::default(),
            access: crate::access::AccessLog::default(),
            forwarder: crate::forward::Forwarder::plain(80),
        }
    }

    /// Reaches the router an app moved to with `forwarder` (decision 0071): on port 80 over plain HTTP unless told.
    #[must_use]
    pub fn with_forwarder(mut self, forwarder: crate::forward::Forwarder) -> Self {
        self.forwarder = forwarder;
        self
    }

    /// Reads the newest routes.json, under its lock.
    pub(crate) fn table<R>(&self, read: impl FnOnce(&Loaded) -> R) -> R {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        read(routes.current(&self.data_dir.join("routes.json")))
    }

    /// The addresses whose `X-Forwarded-For` names the visitor: the proxies in front of this router, and the team's
    /// servers forwarding here for apps that moved here (decision 0071).
    pub(crate) fn trusted(&self) -> Vec<weft_domain::IpNet> {
        let forwarders = self.table(|table| table.forwarders.clone());
        let forwarders = forwarders.into_iter().map(weft_domain::IpNet::host);
        self.trusted_proxies.iter().copied().chain(forwarders).collect()
    }

    /// Reads the visitor's address from the `X-Forwarded-For` of a proxy in `proxies` (`WEFT_TRUSTED_PROXIES`),
    /// and from the connection alone otherwise.
    #[must_use]
    pub fn with_trusted_proxies(mut self, proxies: Vec<weft_domain::IpNet>) -> Self {
        self.trusted_proxies = proxies;
        self
    }

    /// Fetches the remote images deployments allow with `fetcher` (decision 0026); without one, a request
    /// for one is answered 502.
    #[must_use]
    pub fn with_fetcher(mut self, fetcher: impl ImageFetcher + 'static) -> Self {
        self.fetcher = Some(Arc::new(fetcher));
        self
    }

    /// Resizes images with `images` instead of the image crate.
    #[must_use]
    pub fn with_images(mut self, images: impl ImageOptimizer + 'static) -> Self {
        self.images = Arc::new(images);
        self
    }

    /// Where the agent keeps the builds, and the router its caches.
    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Serves HTTPS with `certificates` (on the listener `https::serve` runs), and sends plain HTTP to it for
    /// every host that has one. Visitors reach it over HTTPS, so sign-in cookies are `Secure`.
    #[must_use]
    pub fn with_tls(mut self, certificates: Arc<Certificates>) -> Self {
        self.certificates = Some(certificates);
        "https".clone_into(&mut self.scheme);
        self
    }

    /// Asks for the certificates the hosts whose builds are on this server lack (decision 0018).
    pub async fn issue_certificates(&self) {
        let Some(certificates) = &self.certificates else { return };
        let routes = self.table(|table| table.routes.clone());
        // The hosts it serves, and those it forwards on, which may reach it by this server's address for as long as it
        // is the team's (decision 0071), whatever build they run now. An app arriving is not reached here yet.
        let mut hosts: Vec<String> = routes
            .iter()
            .filter(|route| match route.moving {
                Some(RouteMove::Forwarding { .. }) => true,
                _ => crate::moving::served_here(route) && self.compiled(route).is_ok(),
            })
            .map(|route| route.host.to_ascii_lowercase())
            .collect();
        hosts.sort();
        hosts.dedup();
        // The previews wildcard, where the routing table offers it, proved through the agent (decision 0101).
        let wildcard = self.table(|table| table.wildcard.clone());
        let agent = self.lifecycle.as_ref().map(|lifecycle| crate::dns01::ThroughAgent(lifecycle.agent()));
        let dns01 = agent.as_ref().map(|agent| agent as &dyn weft_ports::Dns01);
        let previews = wildcard.as_deref().and_then(|wildcard| wildcard.strip_prefix("*.")).zip(dns01);
        for problem in certificates.issue_for(&hosts, previews, self.clock.now()).await {
            eprintln!("certificate for {problem}");
        }
    }

    /// Waits `page_after` before showing a browser the waking page, and `hard_limit` before telling
    /// anything else to try again (2 and 30 seconds unless changed: tests change them).
    #[must_use]
    pub fn with_wake_waits(mut self, page_after: Duration, hard_limit: Duration) -> Self {
        self.wake_waits = (page_after, hard_limit);
        self
    }

    /// Freezes idle apps and wakes them through the agent at `link` (decision 0017). Until the agent has
    /// answered this router's hello (`say_hello`), requests for apps wait.
    #[must_use]
    pub fn with_agent(mut self, link: impl AgentLink + 'static) -> Self {
        self.lifecycle = Some(Arc::new(Lifecycle::new(link, RandomTokens.issue())));
        self
    }

    /// Tells the agent this router has started, and learns which apps are frozen. Returns once it has.
    pub async fn say_hello(&self) {
        if let Some(lifecycle) = &self.lifecycle {
            lifecycle.hello().await;
        }
    }

    /// Freezes the apps idle past their route's limit. Every app with a web process that a route points at
    /// counts, visited or not: one never visited since this router started is idle from then.
    pub async fn freeze_idle_apps(&self) {
        let Some(lifecycle) = &self.lifecycle else { return };
        let routes = self.table(|table| table.routes.clone());
        // An app on several hosts freezes only if every one of them lets it, after the longest limit. An app moving
        // through this server and not served here runs nothing here to freeze (decision 0071).
        let mut limits: BTreeMap<String, Option<Duration>> = BTreeMap::new();
        let served = routes.iter().filter(|r| crate::moving::served_here(r));
        for route in served.filter(|r| self.compiled(r).is_ok_and(|c| c.spec.web().is_some())) {
            let limit = route.freeze_after_seconds.map(Duration::from_secs);
            let key = Upstreams::key(&route.project, &route.revision);
            let merged = match limits.get(&key) {
                None => limit,
                Some(known) => known.zip(limit).map(|(a, b)| a.max(b)),
            };
            limits.insert(key, merged);
        }
        let apps: Vec<(String, Option<Duration>)> = limits.into_iter().collect();
        lifecycle.freeze_idle(&apps, self.clock.now()).await;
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
        self.table(|table| table.sign_in.clone())
    }

    /// Whether `token` is one of the project's bypass tokens, by its digest in the newest routes.json, and
    /// reaches production when that is what it is for.
    pub(crate) fn bypass_allows(&self, project: &str, token: &str, production: bool) -> bool {
        let digest = RandomTokens.digest(token);
        self.table(|table| {
            table.bypass.iter().any(|entry| {
                entry.project == project
                    && entry.digest == digest
                    && (!production
                        || TokenScope::parse(&entry.scope) == Some(TokenScope::PreviewsAndProduction))
            })
        })
    }

    /// The public key the control plane signs grants and share links with, from the newest routes.json.
    pub(crate) fn signing_key(&self) -> Option<String> {
        self.table(|table| table.key.clone().or_else(|| table.sign_in.as_ref().map(|s| s.key.clone())))
    }

    /// The project's access policy, from the newest routes.json (decision 0019): the default when the table
    /// names none, or names someone this router cannot read.
    pub(crate) fn access_of(&self, project: &str) -> AccessPolicy {
        let Some(access) = self.table(|table| table.access.iter().find(|a| a.project == project).cloned())
        else {
            return AccessPolicy::default();
        };
        let grantees: Result<Vec<Grantee>, _> =
            access.allowed.iter().map(|who| Grantee::parse(who)).collect();
        // A name it cannot read lets nobody extra in: the policy is read as its team members only.
        grantees.map_or_else(
            |_| AccessPolicy { protect_production: access.protect_production, ..AccessPolicy::default() },
            |grantees| AccessPolicy::from_grantees(&grantees, access.protect_production),
        )
    }

    /// The route for `host` from the newest routes.json, with its project's firewall if it has one, and, when this
    /// server serves it (decision 0071), the request counted as matched to its app until it is sent on (decision
    /// 0035): read under the table's lock, so a load report sees one or the other.
    pub(crate) fn match_route(&self, host: &str) -> Option<(HostRoute, Option<Matched>, Option<Arc<Guard>>)> {
        self.table(|table| {
            let route = table.routes.iter().find(|r| r.host.eq_ignore_ascii_case(host)).cloned()?;
            let guard = table.guard(&route.project);
            let matched = crate::moving::served_here(&route)
                .then(|| self.load.matching(&Upstreams::key(&route.project, &route.revision)));
            Some((route, matched, guard))
        })
    }

    /// The healthy replica of the app serving `route` with the fewest requests in flight, from the newest
    /// upstreams.json, held as busy until the guard is dropped; none while it starts. Chosen and counted under
    /// the upstreams' lock, so a load report sees the request in flight or upstreams read after it.
    pub(crate) fn send_to_replica(&self, route: &HostRoute, matched: &Matched) -> Option<(String, InFlight)> {
        let mut upstreams = self.upstreams.lock().unwrap_or_else(PoisonError::into_inner);
        let known = upstreams.current(&self.data_dir.join("upstreams.json"));
        let addresses = known.upstreams.get(&Upstreams::key(&route.project, &route.revision));
        self.load.send(matched, addresses.map_or(&[][..], Vec::as_slice))
    }

    /// Writes what the router saw since the last report, for the agent (`<data>/load.json`): the newest routing
    /// table's apps and the generation of the newest upstreams, read with the counts under every lock the
    /// requests take, so the report is one moment. Then each minute of the access log that has ended, beside it
    /// (`<data>/access/`).
    pub fn report_load(&self, at_ms: u64) -> std::io::Result<()> {
        // Minutes over are kept on the server before the report lets go of them (decision 0099).
        let now = self.clock.now().as_millis();
        crate::kept_metrics::keep(&self.data_dir, self.meter.ended(now), now)?;
        let report = {
            let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
            let table = routes.current(&self.data_dir.join("routes.json"));
            // An app moving through this server and not served here is sent nothing from here (decision 0071).
            let served = table.routes.iter().filter(|r| crate::moving::served_here(r));
            let routed = served.map(|r| Upstreams::key(&r.project, &r.revision)).collect();
            let mut upstreams = self.upstreams.lock().unwrap_or_else(PoisonError::into_inner);
            let generation = upstreams.current(&self.data_dir.join("upstreams.json")).generation;
            let mut report = self.load.report(generation, at_ms, routed);
            // By the clock that put each answer in its minute.
            report.minutes = self.meter.report(self.clock.now().as_millis());
            if let Some(lifecycle) = &self.lifecycle {
                report.apps = lifecycle.seen();
            }
            report
        };
        crate::load::write(&self.data_dir, &report)?;
        for (minute, lines) in self.access.closed(self.clock.now().as_millis()) {
            crate::access::write(&self.data_dir, minute, &lines)?;
        }
        Ok(())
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
        let output = spec.output.as_ref().map(|output| {
            let (routes, skipped) = output.compile();
            for route in skipped {
                eprintln!("{key}: a route in .vercel/output/config.json is left out: {route}");
            }
            routes
        });
        let compiled = Arc::new(Compiled { spec, table, output });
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
