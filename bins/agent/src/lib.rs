//! The agent: claims jobs from the control plane and runs them on this server.
//!
//! One job at a time. A successful build leaves its checkout in `<data>/builds/<project>/<revision>/` and the
//! host-neutral `DeploySpec` it followed in `<revision>.deploy.json` beside it (outside what is served), which
//! is all the router reads. A build with a web process is done only once that process listens (`apps`).
//! While a build runs, a side thread renews its lease well before it runs out; if the control plane says the
//! lease is gone (another server took the job over), the result is not reported, since the control plane
//! would refuse it (`specs/tla/JobLease.tla`).

mod address;
mod after_release;
mod ahead;
mod answered;
mod app_ports;
mod app_states;
mod apps;
mod archive;
mod archive_open;
mod archive_pack;
mod beside;
mod bucket_watch;
mod build_cache;
mod build_hooks;
mod builds_here;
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
mod gone_builds;
mod held;
mod host_files;
mod hosts;
mod hygiene;
mod hygiene_collect;
mod image_prune;
mod keeping;
mod lasting;
pub mod lines;
mod lines_leaving;
mod listener;
mod missing;
mod moves;
mod moving;
mod nofile_limit;
mod not_yet;
mod one_off;
mod owed;
mod pinned;
mod preload;
mod release_check;
pub mod releases;
mod route_vars;
mod router_lines;
mod runtime_service;
mod runtime_update;
mod runtimes;
mod screenshot;
mod sealed;
mod sending;
mod server_key;
mod services;
mod shelf;
mod smoke;
mod socket;
mod split_runtime;
pub mod ssh_guard;
mod ssh_guard_rules;
pub mod ssh_keys_only;
mod stopped;
mod systems;
mod table;
mod this_server;
mod toolchains;
mod unbuilt;
mod unread;
mod vercel_vars;
mod work;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use weft_adapter_system::SystemClock;
use weft_contracts::{ApiError, RoutingTable};
use weft_ports::{CommandRunner, ImageBuilder, Runtime, Source};

use crate::apps::Apps;
pub use crate::beside::Beside;
use crate::client::Client;
pub use crate::config::Config;
use crate::crons::Crons;
pub use crate::held::LoopDied;
pub use crate::lines_leaving::LinesLeaving;
pub use crate::releases::{Moved, Releases};
pub use crate::runtime_service::serve_runtime;
use crate::sending::Report;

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
    /// A claim that said which routing table it has was held, and then answered with nothing: the table is current.
    RanOut,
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
    /// What is known of the routing table on disk, and what a held claim says of it (decision 0043).
    table: table::Known,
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
    /// The threads it started and goes on without (`beside`).
    beside: Beside,
    /// The releases this agent takes and goes back between (decision 0069).
    releases: Releases,
    /// What is to be said of the apps beside the claims, and was not begun (`sending`).
    sending: sending::Sending,
    /// Which apps answered before the release it runs, and which stopped since (decision 0069).
    answers: after_release::Answers,
    /// What builds an app from its Dockerfile (decision 0077): none where nothing here can.
    images: Option<Arc<dyn ImageBuilder>>,
    /// When the image builder's store was last pruned (decision 0192).
    images_pruned: Mutex<Option<std::time::Instant>>,
    /// What the routed apps wrote to this server's disk, and what of it was sent (decision 0082).
    disk: disk::DiskWatch,
    /// What the control plane last took of the apps this server serves (decision 0097).
    states: app_states::StatesSent,
    /// The stopped projects of which nothing is left here (decision 1829).
    ended: stopped::Ended,
    /// What the control plane last took of this server's hygiene (decision 0212).
    hygiene: hygiene::HygieneSent,
    /// What the caches of the apps built here sent to the team's bucket (decision 0106).
    caches: caches::Caches,
    /// The floor of free disk kept on this server (decision 0185).
    floor: Arc<disk_floor::FloorWatch>,
    /// Held while a build here is deleted, and as a job begins to make one or a command to copy one (`builds_here`).
    deleting: Arc<Mutex<()>>,
    /// The builds of removed previews it asks about, and those it is to delete (decision 1000).
    gone: Mutex<gone_builds::Asking>,
    /// When it last asked for word of a release alone, its routing table being one it could not take (`unread`).
    asked_unread: Mutex<Option<std::time::Instant>>,
    /// The team's services on this server: what it was told to run, and what it says of them (`services`).
    services: Arc<services::Services>,
    /// The apps routed to a revision this server has no build of yet.
    unbuilt: unbuilt::Unbuilt,
    /// Set once the listener the router asks for freezes and wakes has ended: the agent leaves then (`held`).
    deaf: Arc<AtomicBool>,
    /// Where the control plane's word on this agent's own lines goes (decision 0939): to none until `sends_lines`.
    lines: OnceLock<LinesLeaving>,
    /// The same of the router's, handed to this agent (`router_lines`).
    router_lines: OnceLock<LinesLeaving>,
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
        let mut client = Client::new(
            &config.control_plane,
            &config.token,
            config.server.as_str(),
            (memory_mb, cpus),
            address,
            &config.data_dir,
        );
        one_off::clear_runs(&config.data_dir);
        archive::clear_unfinished(&config.data_dir);
        let releases = Releases::standard(&config.data_dir).with_roots(config.cert_file.clone());
        client.updates_itself(releases.updates_itself());
        client.trusts_too(config.cert_file.clone());
        let answers = after_release::Answers::at_start(&config.data_dir);
        client.plain_processes(!runtime.takes_calls());
        let runtime: Arc<dyn Runtime + Send + Sync> = Arc::from(runtime);
        client.runs_services(services::CanRun::new(&runtime));
        let apps = Arc::new(Apps::new(
            config.data_dir.clone(),
            Box::new(runtime),
            config.start_timeout,
            Box::new(SystemClock),
        ));
        let crons = Arc::new(Crons::new(config.data_dir.clone(), &config.router));
        let deliverer = Arc::new(deliveries::Deliverer::new(config.data_dir.clone(), &config.router));
        let (working, shipping) = (Mutex::default(), Mutex::default());
        let (buckets, keeping) = (Arc::new(shelf::s3) as shelf::Opener, keeping::Keeping::default());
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
            table: table::Known::default(),
            working,
            owed: Mutex::default(),
            shipping,
            buckets,
            keeping,
            beside: Beside::default(),
            releases,
            sending: sending::Sending::default(),
            answers,
            images: None,
            images_pruned: Mutex::new(None),
            disk: disk::DiskWatch::default(),
            states: app_states::StatesSent::default(),
            ended: stopped::Ended::default(),
            hygiene: hygiene::HygieneSent::default(),
            caches: caches::Caches::default(),
            floor,
            deleting: Arc::default(),
            gone: Mutex::default(),
            asked_unread: Mutex::default(),
            services: Arc::default(),
            unbuilt: unbuilt::Unbuilt::default(),
            deaf: Arc::default(),
            lines: OnceLock::new(),
            router_lines: OnceLock::new(),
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
    /// to do. The claim is answered at once: `run_until` is what holds it. What was to be said of the apps
    /// is sent by the time it ends.
    pub fn run_once(&self) -> Result<Option<Done>, ApiError> {
        Ok(match self.with_senders(|| self.turn(None, &mut || {}))? {
            Turn::Worked(done) => Some(done),
            // An update is acted on by `run_until`, which can stop the agent for systemd to start the release.
            Turn::Changed | Turn::Nothing | Turn::RanOut | Turn::Update(_) => None,
        })
    }

    /// One turn: refresh the routes and the apps, and go on from there (`turn_after`).
    fn turn(&self, hold: Option<u64>, before_claim: &mut dyn FnMut()) -> Result<Turn, ApiError> {
        self.turn_after(self.sync(), hold, before_claim)
    }

    /// The rest of a turn whose routes and apps were `synced`: send again a report that got no answer, and only with
    /// none left to send call `before_claim`, claim (held for `hold` seconds when given), and run the job.
    fn turn_after(
        &self,
        synced: Result<(), ApiError>,
        hold: Option<u64>,
        before_claim: &mut dyn FnMut(),
    ) -> Result<Turn, ApiError> {
        if let Err(error) = synced {
            return self.ask_for_a_release(error);
        }
        if let Some(done) = self.tell_again()? {
            return Ok(Turn::Worked(done));
        }
        self.go_over_what_moved()?;
        let table = self.asked_routes();
        // A routed revision with no build here (a new data folder, or an app moving here) is built here, from the
        // team's bucket or again from its commit.
        let missing = table.as_ref().map(|t| missing::missing(&self.config.data_dir, t)).unwrap_or_default();
        // How far each move this server takes part in has got; a claim is not held while one waits on it.
        let moves = table.as_ref().map(|t| moves::reports(t, &*self.apps)).unwrap_or_default();
        let hold = hold.filter(|_| !table.as_ref().is_some_and(moves::acting));
        let holds = hold.zip(self.table.gone_over());
        let compared = holds.is_some();
        before_claim();
        let asked = Instant::now();
        let claim = || self.client.claim(missing, holds.clone(), self.releases.went_back(), moves);
        let claimed = self.table.claimed_with(holds.as_ref(), claim)?;
        self.told_of_lines(claimed.lines_from);
        // Answered: the release running is healthy, and what it went back from has been said.
        self.releases.called_in();
        self.answers.called_in(self.apps.now().as_millis());
        if let Some(update) = claimed.update {
            return Ok(Turn::Update(update));
        }
        let Some(job) = claimed.job else {
            return Ok(match claimed.changed {
                true => Turn::Changed,
                false if compared && asked.elapsed() >= held::EVERY => Turn::RanOut,
                false => Turn::Nothing,
            });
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
        self.keep_to(self.refresh_routes(false))
    }

    /// Runs the apps the routing table points at, `fetched` just now, and sends what there is to report, or asks
    /// for it to be sent.
    fn keep_to(&self, fetched: Result<RoutingTable, ApiError>) -> Result<(), ApiError> {
        let fetched = self.table_for_a_turn(fetched);
        for problem in self.apps.keep_routed(fetched.is_ok() && !self.owes_what_no_table_routes()) {
            tracing::error!(reason = %problem, "an app here is not run as its route says");
        }
        fetched?;
        self.ship_logs();
        // Sent beside what follows: the next claim waits for none of them (`sending`).
        Report::ALL.into_iter().for_each(|report| self.sending.ask(report));
        // Hygiene is not shipped here: probes can take seconds (apt / sshd), and sync runs on the claim path
        // and again the moment a build goes live. keep_house ships it off that path (decision 0212).
        self.ship_caches();
        self.keep_waiting();
        self.watch_bucket();
        Ok(())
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
