//! The agent: claims jobs from the control plane and runs them on this server.
//!
//! One job at a time. A successful build leaves its checkout in `<data>/builds/<project>/<revision>/` and the
//! host-neutral `DeploySpec` it followed in `<revision>.deploy.json` beside it (outside what is served), which
//! is all the router reads. A build with a web process is done only once that process listens (`apps`).
//! While a build runs, a side thread renews its lease well before it runs out; if the control plane says the
//! lease is gone (another server took the job over), the result is not reported, since the control plane
//! would refuse it (`specs/tla/JobLease.tla`).

mod address;
mod ahead;
mod app_ports;
mod app_states;
mod apps;
mod archive;
mod archive_open;
mod archive_pack;
mod bucket_watch;
mod build_cache;
mod build_hooks;
mod caches;
mod caches_files;
mod caches_keep;
mod call_signing;
mod claimed;
mod client;
pub mod config;
mod cron_commands;
mod crons;
mod deliveries;
mod disk;
mod disk_floor;
mod edge;
mod equip;
mod folder;
mod held;
mod host_files;
mod hosts;
mod hygiene;
mod hygiene_collect;
mod image_prune;
mod keeping;
mod lasting;
pub mod lines;
mod listener;
mod missing;
mod moves;
mod moving;
mod nofile_limit;
mod one_off;
mod owed;
mod pinned;
mod preload;
mod release_check;
pub mod releases;
mod route_vars;
mod runtime_service;
mod runtime_update;
mod runtimes;
mod screenshot;
mod server_key;
mod shelf;
mod smoke;
mod socket;
mod split_runtime;
mod systems;
mod this_server;
mod toolchains;
mod unbuilt;
mod unread;
mod vercel_vars;
mod work;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use weft_adapter_system::SystemClock;
use weft_contracts::{ApiError, ErrorCode, RoutingTable};
use weft_ports::{CommandRunner, ImageBuilder, Runtime, Source};

use crate::apps::Apps;
use crate::client::Client;
pub use crate::config::Config;
use crate::crons::Crons;
pub use crate::held::LoopDied;
pub use crate::releases::{Moved, Releases};
pub use crate::runtime_service::serve_runtime;

/// The agent's own readers of what reaches it from outside, which the fuzz targets reach (decision 0117): a folder
/// someone uploaded to deploy, unpacked, and the sums a release is checked against.
pub mod parsers {
    pub use crate::archive::unpack_upload;
    pub use crate::release_check::listed as listed_sum;
}

/// What one turn of the loop did with a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub job: String,
    pub outcome: Result<(), String>,
    /// False when the lease was lost while working, so the control plane has ended the job or handed it on.
    pub reported: bool,
}

/// What one turn found.
enum Turn {
    Worked(Done),
    /// A held claim answered early: the routing table moved since it was read.
    Changed,
    Nothing,
    /// The control plane said to take a release or go back, with no job (decision 0069).
    Update(weft_contracts::Update),
}

pub struct Agent {
    config: Config,
    client: Client,
    source: Box<dyn Source + Send + Sync>,
    /// Shared with the threads that run crons' commands (decision 0095).
    runner: Arc<dyn CommandRunner + Send + Sync>,
    apps: Arc<Apps>,
    crons: Arc<Crons>,
    /// Delivers the background jobs of the productions placed here (`deliveries`).
    deliverer: Arc<deliveries::Deliverer>,
    /// The `ETag` of the routing table last written, which a held claim carries (decision 0043). Held while a table
    /// is fetched and written, so an older one never lands over a newer.
    etag: Mutex<Option<String>>,
    /// Held while a job is worked on, so what the house-keeping does only on a server with nothing to do waits.
    working: Mutex<()>,
    /// The job whose report the control plane has not answered, if one is (`owed`).
    owed: Mutex<Option<owed::Owed>>,
    /// Held while log lines are collected and sent, so two threads never send the same lines.
    shipping: Mutex<()>,
    /// Opens the team's bucket from what the control plane hands over (`shelf`).
    buckets: shelf::Opener,
    /// Builds sent to the team's bucket, one at a time, and those it has not taken yet (`keeping`).
    keeping: keeping::Keeping,
    /// The releases this agent takes and goes back between (decision 0069).
    releases: Releases,
    /// What builds an app from its Dockerfile (decision 0077): none where nothing here can.
    images: Option<Box<dyn ImageBuilder>>,
    /// When the image builder's store was last pruned (decision 0192).
    images_pruned: Mutex<Option<std::time::Instant>>,
    /// What the routed apps wrote to this server's disk, and what of it was sent (decision 0082).
    disk: disk::DiskWatch,
    /// What the control plane last took of the apps this server serves (decision 0097).
    states: app_states::StatesSent,
    /// What the control plane last took of this server's hygiene (decision 0212).
    hygiene: hygiene::HygieneSent,
    /// What the caches of the apps built here sent to the team's bucket (decision 0106).
    caches: caches::Caches,
    /// The floor of free disk kept on this server (decision 0185).
    floor: Arc<disk_floor::FloorWatch>,
    /// When it last asked for word of a release alone, its routing table being one it could not take (`unread`).
    asked_unread: Mutex<Option<std::time::Instant>>,
    /// The apps routed to a revision this server has no build of yet.
    unbuilt: unbuilt::Unbuilt,
    /// Set once the listener the router asks for freezes and wakes has ended: the agent leaves then (`held`).
    deaf: Arc<AtomicBool>,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent").field("config", &self.config).finish_non_exhaustive()
    }
}

impl Agent {
    pub fn new(
        config: Config,
        source: Box<dyn Source + Send + Sync>,
        runner: Box<dyn CommandRunner + Send + Sync>,
        runtime: Box<dyn Runtime + Send + Sync>,
    ) -> Self {
        let memory_mb = config.memory_mb.or_else(this_server::memory);
        let cpus = config.cpus.or_else(this_server::processors);
        let address = config.public_address.or_else(|| address::towards(&config.control_plane));
        let server = config.server.as_str();
        let mut client = Client::new(
            &config.control_plane,
            &config.token,
            server,
            (memory_mb, cpus),
            address,
            &config.data_dir,
        );
        one_off::clear_runs(&config.data_dir);
        let releases = Releases::standard(&config.data_dir);
        client.updates_itself(releases.updates_itself());
        client.plain_processes(!runtime.takes_calls());
        let apps = Arc::new(Apps::new(
            config.data_dir.clone(),
            runtime,
            config.start_timeout,
            Box::new(SystemClock),
        ));
        let crons = Arc::new(Crons::new(config.data_dir.clone(), &config.router));
        let deliverer = Arc::new(deliveries::Deliverer::new(config.data_dir.clone(), &config.router));
        let (etag, working, shipping) = (Mutex::default(), Mutex::default(), Mutex::default());
        let (buckets, keeping) = (Box::new(shelf::s3) as shelf::Opener, keeping::Keeping::default());
        let floor =
            Arc::new(disk_floor::FloorWatch::of_this_server(config.data_dir.clone(), config.disk_floor));
        Self {
            config,
            client,
            source,
            runner: Arc::from(runner),
            apps,
            crons,
            deliverer,
            etag,
            working,
            owed: Mutex::default(),
            shipping,
            buckets,
            keeping,
            releases,
            images: None,
            images_pruned: Mutex::new(None),
            disk: disk::DiskWatch::default(),
            states: app_states::StatesSent::default(),
            hygiene: hygiene::HygieneSent::default(),
            caches: caches::Caches::default(),
            floor,
            asked_unread: Mutex::default(),
            unbuilt: unbuilt::Unbuilt::default(),
            deaf: Arc::default(),
        }
    }

    /// Listens for the router beside it, which asks for idle apps to be frozen and woken (decision 0017),
    /// at `<data>/agent.sock`, on a thread of its own.
    pub fn listen(&self) -> std::io::Result<std::thread::JoinHandle<()>> {
        let deaf = Arc::clone(&self.deaf);
        socket::listen(
            &self.apps,
            self.client.clone(),
            &self.config.data_dir.join(weft_contracts::AGENT_SOCKET),
            move || deaf.store(true, Ordering::SeqCst),
        )
    }

    /// Refreshes the routes and the apps, then claims one job and runs it. `None` when there was nothing
    /// to do. The claim is answered at once: `run_until` is what holds it.
    pub fn run_once(&self) -> Result<Option<Done>, ApiError> {
        Ok(match self.turn(None, &mut || {})? {
            Turn::Worked(done) => Some(done),
            // An update is acted on by `run_until`, which can stop the agent for systemd to start the release.
            Turn::Changed | Turn::Nothing | Turn::Update(_) => None,
        })
    }

    /// One turn: refresh the routes and the apps, send again a report that got no answer, and only with none left to
    /// send call `before_claim`, claim (held for `hold` seconds when given), and run the job.
    fn turn(&self, hold: Option<u64>, before_claim: &mut dyn FnMut()) -> Result<Turn, ApiError> {
        if let Err(error) = self.sync() {
            return self.ask_for_a_release(error);
        }
        if let Some(done) = self.tell_again()? {
            return Ok(Turn::Worked(done));
        }
        let table = self.asked_routes();
        // A routed revision with no build here (a new data folder, or an app moving here) is built here, from the
        // team's bucket or again from its commit.
        let missing = table.as_ref().map(|t| missing::missing(&self.config.data_dir, t)).unwrap_or_default();
        // How far each move this server takes part in has got; a claim is not held while one waits on it.
        let moves = table.as_ref().map(|t| moves::reports(t, &*self.apps)).unwrap_or_default();
        let hold = hold.filter(|_| !table.as_ref().is_some_and(moves::acting));
        let etag = self.etag.lock().unwrap_or_else(PoisonError::into_inner).clone();
        before_claim();
        let claimed = self.client.claim(missing, hold.zip(etag), self.releases.went_back(), moves)?;
        // Answered: the release running is healthy, and what it went back from has been said.
        self.releases.called_in();
        if let Some(update) = claimed.update {
            return Ok(Turn::Update(update));
        }
        let Some(job) = claimed.job else {
            return Ok(if claimed.changed { Turn::Changed } else { Turn::Nothing });
        };
        self.do_claimed(&job)
    }

    /// Leaves this server's apps running when the agent stops, for the next agent to take over: what an
    /// upgrade or a restart does, so every app keeps serving (decision 0034).
    pub fn hand_over_apps(&self) {
        self.apps.hand_over();
    }

    /// Fetches the routing table, hands it to the router, and runs the apps it points at.
    /// If the control plane is out of reach, the apps of the last table keep running (and crashed ones are
    /// restarted) all the same, as the router keeps serving it.
    fn sync(&self) -> Result<(), ApiError> {
        let fetched = self.refresh_routes(false);
        for problem in self.apps.keep_routed(fetched.is_ok() && !self.owes_what_no_table_routes()) {
            eprintln!("{problem}");
        }
        fetched?;
        self.ship_logs();
        self.ship_metrics();
        self.ship_disk();
        self.ship_states();
        // Hygiene is not shipped here: probes can take seconds (apt / sshd), and sync runs on the claim path
        // and again the moment a build goes live. keep_house ships it off that path (decision 0212).
        self.ship_caches();
        self.keep_waiting();
        self.watch_bucket();
        Ok(())
    }

    /// Sends each app's minutes that changed since the last turn (decision 0054). What the control plane does
    /// not take is sent again next turn, while the router still reports it.
    fn ship_metrics(&self) {
        let minutes = self.apps.minutes_to_send(self.apps.read_load().as_ref());
        if minutes.is_empty() {
            return;
        }
        match self.client.metrics(&minutes) {
            Ok(()) => self.apps.minutes_sent(&minutes),
            Err(error) => eprintln!("metrics not sent, trying again next turn: {}", error.message),
        }
    }

    /// Sends what the apps printed since the last turn. If the control plane does not take it, it is sent
    /// again next turn: nothing is lost to an outage.
    fn ship_logs(&self) {
        let _shipping = self.shipping.lock().unwrap_or_else(PoisonError::into_inner);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let collected = self.apps.collect_logs(u64::try_from(now.as_millis()).unwrap_or(u64::MAX));
        if collected.lines.is_empty() {
            self.apps.sent(collected);
            return;
        }
        match self.client.logs(&collected.lines) {
            Ok(()) => self.apps.sent(collected),
            Err(error) => eprintln!("logs not sent, trying again next turn: {}", error.message),
        }
    }

    /// The routing table last written, if there is one.
    fn last_routes(&self) -> Option<RoutingTable> {
        last_routes(&self.config.data_dir)
    }

    /// Writes the control plane's routing table to `<data>/routes.json` for the router, as far as this server can
    /// serve it (`unbuilt`), atomically, so the router never reads half a file. If the control plane cannot be
    /// reached, the last table stays, and the router keeps serving it. `working` says a job runs meanwhile.
    fn refresh_routes(&self, working: bool) -> Result<RoutingTable, ApiError> {
        let mut held = self.etag.lock().unwrap_or_else(PoisonError::into_inner);
        let (asked, etag) = self.client.routes().map_err(unread::said)?;
        let asked = unread::known(asked, || self.asked_routes());
        let table = self.take_routes(&asked, working);
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(&table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        // Not Internal: a full disk is no reason to ask for a release, which it could not hold either (`unread`).
        written
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("cannot write routes.json: {e}")))?;
        *held = etag;
        edge::write_addresses(&self.config.data_dir, asked.edge.as_ref());
        Ok(asked)
    }
}

/// The routing table last written in `data_dir`, if there is one.
pub(crate) fn last_routes(data_dir: &std::path::Path) -> Option<RoutingTable> {
    serde_json::from_slice(&std::fs::read(data_dir.join("routes.json")).ok()?).ok()
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "starting_tests.rs"]
mod starting_tests;
