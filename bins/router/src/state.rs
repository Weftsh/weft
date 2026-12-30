//! What the router knows, all of it from files the agent writes: the routing table (`<data>/routes.json`),
//! where each app listens (`<data>/upstreams.json`), both reloaded when they change, and each build's
//! compiled routes (`<data>/builds/<project>/<revision>.deploy.json`, cached).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::extract::Request;
use weft_adapter_crypto::RandomTokens;
use weft_contracts::{HostRoute, Upstreams};
use weft_domain::Timestamp;
use weft_domain::{AccessPolicy, DeploySpec, Grantee, Serves, TokenScope};
use weft_ports::{Clock, ImageFetcher, ImageOptimizer, Tokens};

use crate::build_root::BuildRoot;
pub(crate) use crate::compiled::Compiled;
use crate::compiled::CompiledBuilds;
use crate::files::{Served, Site};
use crate::firewall::Loaded;
use crate::lifecycle::{AgentLink, Lifecycle};
use crate::names::FORWARDED_FOR;
use crate::proxy::{AppClient, client};
use crate::tls::Certificates;
use crate::waits::Waits;
use crate::watched::Watched;

#[path = "issuing.rs"]
mod issuing;
#[path = "matching.rs"]
mod matching;
#[path = "reporting.rs"]
mod reporting;
pub(crate) use reporting::all_written;

/// The wall clock.
#[derive(Debug, Clone, Copy)]
struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        Timestamp::from_millis(u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
    }
}

pub struct RouterState {
    data_dir: PathBuf,
    pub(crate) routes: Watched<Loaded>,
    upstreams: Watched<Upstreams>,
    /// Held while a request chooses and counts its replica, and while a load report reads the upstreams' generation
    /// and the counts, so the report sees the request in flight or upstreams read after it.
    choosing: Mutex<()>,
    compiled: CompiledBuilds,
    pub(crate) client: AppClient,
    /// `http` or `https`: how visitors reach this router.
    pub(crate) scheme: String,
    pub(crate) clock: Arc<dyn Clock>,
    /// Freezes idle apps and wakes them through the agent; without one, apps are always on.
    pub(crate) lifecycle: Option<Arc<Lifecycle>>,
    /// How long a browser waits on a waking app before the waking page, and how long anything else waits.
    pub(crate) wake_waits: (Duration, Duration),
    /// How long whoever is at the other end of a connection has for each step of it.
    pub(crate) waits: Waits,
    /// HTTPS: the certificates it serves and issues; without them, plain HTTP only.
    pub(crate) certificates: Option<Arc<Certificates>>,
    /// Resizes images for `/_vercel/image`.
    pub(crate) images: crate::image_work::ImageWork,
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
    /// Prerendered functions' answers: their turns, marks and room (decision 0148).
    pub(crate) pages: crate::page_cache::PageCache,
    /// Whose turn it is for each host an edge server passes to several servers (decision 0178).
    pub(crate) turns: crate::turns::Turns,
    pub(crate) rounds: crate::rounds::Rounds,
    /// Who has connections open here, each address held to its part of them.
    pub(crate) connections: crate::connections::Connections,
    /// Who reads the projects' whole logs now (decision 0085).
    pub(crate) whole_logs: crate::whole_log::Readers,
    /// What it knows of the services here that people open at an address.
    pub(crate) service_hosts: crate::service_hosts::ServiceHosts,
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
            routes: Watched::default(),
            upstreams: Watched::default(),
            choosing: Mutex::default(),
            compiled: CompiledBuilds::default(),
            client: client(),
            scheme: "http".to_owned(),
            clock: Arc::new(WallClock),
            lifecycle: None,
            wake_waits: (crate::waking::PAGE_AFTER, crate::waking::HARD_LIMIT),
            waits: Waits::GIVEN,
            certificates: None,
            images: crate::image_work::ImageWork::over(weft_adapter_images::RasterImages),
            fetcher: None,
            load: Arc::default(),
            gzipped: crate::gzip::Gzipped::default(),
            trusted_proxies: Vec::new(),
            limiter: crate::limiter::Limiter::default(),
            identities: crate::identity::Identities::default(),
            access: crate::access::AccessLog::default(),
            forwarder: crate::forward::Forwarder::plain(80),
            pages: crate::page_cache::PageCache::default(),
            turns: crate::turns::Turns::default(),
            rounds: crate::rounds::Rounds::default(),
            connections: crate::connections::Connections::of_this_process(),
            whole_logs: crate::whole_log::Readers::default(),
            service_hosts: crate::service_hosts::ServiceHosts::default(),
        }
    }

    /// Reaches the router an app moved to with `forwarder` (decision 0071): on port 80 over plain HTTP unless told.
    #[must_use]
    pub fn with_forwarder(mut self, forwarder: crate::forward::Forwarder) -> Self {
        self.forwarder = forwarder;
        self
    }

    /// Reads the newest routes.json, waiting on nobody (`Watched`).
    pub(crate) fn table<R>(&self, read: impl FnOnce(&Loaded) -> R) -> R {
        read(&self.routes.current(&self.data_dir.join("routes.json")))
    }

    /// Reads the newest routes.json as `table` does, but waits for another caller reading a change: for a caller the
    /// table before it misleads (a peer the change adds, turned away).
    pub(crate) fn fresh_table<R>(&self, read: impl FnOnce(&Loaded) -> R) -> R {
        read(&self.routes.fresh(&self.data_dir.join("routes.json")))
    }

    /// The addresses whose `X-Forwarded-For` names `request`'s visitor: the proxies in front of this router, and the
    /// team's servers forwarding here for apps that moved here (decision 0071); none for a request without one, which
    /// is whoever connected's. With one, a change another caller is reading is waited for: the table before it would
    /// take a visitor of the forwarder it adds for that server (`specs/tla/TableLooks.tla`).
    pub(crate) fn trusted(&self, request: &Request) -> Vec<weft_domain::IpNet> {
        if !request.headers().contains_key(FORWARDED_FOR) {
            return Vec::new();
        }
        // A forwarder with a key is believed over the channel alone (decision 0167, `hopped`), never by its address.
        let forwarders = self.fresh_table(|table| crate::peers::believed_by_address(table));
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
        self.images = crate::image_work::ImageWork::over(images);
        self
    }

    /// Where the agent keeps the builds, and the router its caches.
    pub fn data_dir(&self) -> &Path {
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

    /// Waits `page_after` before showing a browser the waking page, and `hard_limit` before telling
    /// anything else to try again (2 and 30 seconds unless changed: tests change them).
    #[must_use]
    pub fn with_wake_waits(mut self, page_after: Duration, hard_limit: Duration) -> Self {
        self.wake_waits = (page_after, hard_limit);
        self
    }

    /// Gives whoever is at the other end of a connection `within` for each step of it, in place of the seconds a real
    /// visitor or router has: for a test whose machine may stop for longer, and which is about none of those limits.
    #[must_use]
    pub const fn with_waits(mut self, within: Duration) -> Self {
        self.waits = Waits::all(within);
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
        let routes: Vec<HostRoute> = self.table(|table| table.every_route().cloned().collect());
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

    /// Whether `signature` over `message` was made under a key grants may be signed under (`Loaded::signed`), one that a
    /// change another caller is reading adds too.
    pub(crate) fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        let by = |table: &Loaded| table.signed(message, signature);
        self.table(by) || self.fresh_table(by)
    }

    /// The routes of `route`'s build, compiled once.
    pub(crate) fn compiled(&self, route: &HostRoute) -> Result<Arc<Compiled>, String> {
        self.compiled.of(&self.builds(route), route, || self.routes.held())
    }

    /// The files a build serves (`Serves`); none when their folder leaves the checkout (itself or by a link).
    pub(crate) fn site(&self, route: &HostRoute, spec: &DeploySpec) -> Option<Site> {
        let checkout = self.builds(route).join(&route.revision);
        let project = spec.root().ok()?.map(|root| PathBuf::from(root.as_str())).unwrap_or_default();
        // Each case is spelled out: a new one is decided here, and never serves the checkout, which is source, by default.
        let (folder, served) = match spec.serves() {
            Serves::Output(folder) => (project.join(folder), Served::Output),
            Serves::Checkout => (project, Served::Checkout),
            // Functions in `api/` answer only what the files do not (decision 0135).
            Serves::CheckoutWithFunctions => (project, Served::CheckoutWithFunctions),
            Serves::App | Serves::Nothing => return None,
        };
        Some(Site { root: BuildRoot::new(&checkout, folder)?, clean_urls: spec.url_style.clean_urls, served })
    }

    /// A build output's `functions/`, for prerender fallbacks: not through `static/`, which may be absent.
    pub(crate) fn functions(&self, route: &HostRoute, spec: &DeploySpec) -> Option<BuildRoot> {
        let checkout = self.builds(route).join(&route.revision);
        let project = spec.root().ok()?.map(|root| PathBuf::from(root.as_str())).unwrap_or_default();
        BuildRoot::new(&checkout, project.join(".vercel/output/functions"))
    }

    fn builds(&self, route: &HostRoute) -> PathBuf {
        self.data_dir.join("builds").join(&route.project)
    }
}

/// What one routing table says of who may see a project: read off the same table throughout a judgement
/// (`preview::gate`).
impl Loaded {
    /// Whether it has `project` at `host`. One that does not has none of its rules either, and says nothing of who may
    /// come to it: a project without any lets in its whole team, and any address.
    pub(crate) fn has(&self, host: &str, project: &str) -> bool {
        self.every_route().any(|route| route.host.eq_ignore_ascii_case(host) && route.project == project)
    }

    /// Whether `token` is one of the project's bypass tokens, by its digest, and opens what is asked for. One for
    /// something this router does not know, from a newer control plane, opens nothing.
    pub(crate) fn bypass_allows(&self, project: &str, token: &str, production: bool) -> bool {
        let digest = RandomTokens.digest(token);
        self.bypass.iter().any(|entry| {
            entry.project == project
                && entry.digest == digest
                && match TokenScope::parse(&entry.scope) {
                    Some(TokenScope::PreviewsAndProduction) => true,
                    Some(TokenScope::Previews) => !production,
                    None => false,
                }
        })
    }

    /// The public keys a grant or share link may be signed under: every key the control plane checks grants under while
    /// its secret key changes (decision 0176), else the one it signs with.
    pub(crate) fn signing_keys(&self) -> Vec<String> {
        if !self.keys.is_empty() {
            return self.keys.clone();
        }
        let key = self.key.clone().or_else(|| self.sign_in.as_ref().map(|s| s.key.clone()));
        key.into_iter().collect()
    }

    /// Whether `signature` over `message` was made under a key grants may be signed under.
    pub(crate) fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        use weft_ports::SignatureCheck;
        self.signing_keys()
            .iter()
            .any(|key| weft_adapter_crypto::Ed25519Check.verify(key, message, signature))
    }

    /// The project's access policy (decision 0019): the default when the table names none. Someone it names whom this
    /// router cannot read, a kind of a later release's, is let in by nothing, and so is everyone else the policy does
    /// not name.
    pub(crate) fn access_of(&self, project: &str) -> AccessPolicy {
        let Some(access) = self.access.iter().find(|a| a.project == project).cloned() else {
            return AccessPolicy::default();
        };
        // Never the default for want of one name: that lets in the whole team, which this policy may have left out.
        let read: Vec<Grantee> = access.allowed.iter().filter_map(|who| Grantee::parse(who).ok()).collect();
        let policy = AccessPolicy::from_grantees(&read, access.protect_production);
        AccessPolicy { revoked_links: access.revoked_links.into_iter().collect(), ..policy }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "serve_nothing_tests.rs"]
mod nothing_tests;
