//! The agent: claims jobs from the control plane and runs them on this server.
//!
//! One job at a time. A successful build leaves its checkout in `<data>/builds/<project>/<revision>/` and the
//! host-neutral `DeploySpec` it followed in `<revision>.deploy.json` beside it (outside what is served), which
//! is all the router reads. A build with a web process is done only once that process listens (`apps`).
//! While a build runs, a side thread renews its lease well before it runs out; if the control plane says the
//! lease is gone (another server took the job over), the result is not reported, since the control plane
//! would refuse it (`specs/tla/JobLease.tla`).

mod address;
mod app_ports;
mod apps;
mod archive;
mod client;
pub mod config;
mod crons;
mod deliveries;
mod held;
mod listener;
mod missing;
mod moves;
mod moving;
mod release_check;
pub mod releases;
mod runtimes;
mod shelf;
mod socket;
mod work;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_adapter_git::GitSource;
use weft_adapter_system::SystemClock;
use weft_contracts::{AgentLogLine, ApiError, AssignedJob, ErrorCode, RoutingTable};
use weft_ports::{CommandRunner, Runtime, Source};

use crate::apps::Apps;
use crate::client::Client;
pub use crate::config::Config;
use crate::crons::Crons;
pub use crate::releases::{Moved, Releases};

/// What one turn of the loop did with a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub job: String,
    pub outcome: Result<(), String>,
    /// False when the lease was lost while working, so the control plane already gave the job to another server.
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
    runner: Box<dyn CommandRunner + Send + Sync>,
    apps: Arc<Apps>,
    crons: Arc<Crons>,
    /// Delivers the background jobs of the productions placed here (`deliveries`).
    deliverer: Arc<deliveries::Deliverer>,
    /// The `ETag` of the routing table last written, which a held claim carries (decision 0043).
    etag: Mutex<Option<String>>,
    /// Held while a job is worked on: its build starts the new revision's processes before any routing table
    /// names them, so nothing else reconciles the apps meanwhile (`held`).
    working: Mutex<()>,
    /// Held while log lines are collected and sent, so two threads never send the same lines.
    shipping: Mutex<()>,
    /// Opens the team's bucket from what the control plane hands over (`shelf`).
    buckets: shelf::Opener,
    /// Held while a build is packed and sent to the team's bucket, one at a time.
    keeping: Arc<Mutex<()>>,
    /// The releases this agent takes and goes back between (decision 0069).
    releases: Releases,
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
        let memory_mb = config.memory_mb.or_else(client::memory_on_this_server);
        let folder = missing::folder_id(&config.data_dir);
        let address = config.public_address.or_else(|| address::towards(&config.control_plane));
        let server = config.server.as_str();
        let mut client =
            Client::new(&config.control_plane, &config.token, server, memory_mb, address, folder);
        let releases = Releases::standard(&config.data_dir);
        client.updates_itself(releases.updates_itself());
        let apps = Arc::new(Apps::new(
            config.data_dir.clone(),
            runtime,
            config.start_timeout,
            Box::new(SystemClock),
        ));
        let crons = Arc::new(Crons::new(config.data_dir.clone(), &config.router));
        let deliverer = Arc::new(deliveries::Deliverer::new(config.data_dir.clone(), &config.router));
        let (etag, working, shipping) = (Mutex::default(), Mutex::default(), Mutex::default());
        let (buckets, keeping) = (Box::new(shelf::s3) as shelf::Opener, Arc::default());
        Self {
            config,
            client,
            source,
            runner,
            apps,
            crons,
            deliverer,
            etag,
            working,
            shipping,
            buckets,
            keeping,
            releases,
        }
    }

    /// The same agent, opening the team's bucket with `open` instead of over S3 (tests keep it in memory).
    #[must_use]
    pub fn with_buckets<T: weft_ports::ObjectStore + 'static>(
        mut self,
        open: impl Fn(&weft_contracts::AgentBucket) -> Result<T, String> + Send + Sync + 'static,
    ) -> Self {
        self.buckets =
            Box::new(move |bucket| open(bucket).map(|store| Arc::new(store) as Arc<dyn shelf::Shelf>));
        self
    }

    /// The same agent, telling time by `clock` (tests move time instead of waiting).
    #[must_use]
    pub fn with_clock(mut self, clock: impl weft_ports::Clock + 'static) -> Self {
        if let Some(apps) = Arc::get_mut(&mut self.apps) {
            apps.set_clock(Box::new(clock));
        }
        self
    }

    /// Listens for the router beside it, which asks for idle apps to be frozen and woken (decision 0017),
    /// at `<data>/agent.sock`, on a thread of its own.
    pub fn listen(&self) -> std::io::Result<std::thread::JoinHandle<()>> {
        socket::listen(&self.apps, &self.config.data_dir.join(weft_contracts::AGENT_SOCKET))
    }

    /// The agent as it runs on a server: code from git, apps in containers where runc can make them (decision
    /// 0047), and each build command in a container of its own beside them (decision 0062).
    pub fn standard(config: Config) -> std::io::Result<Self> {
        let source = Box::new(GitSource::new(config.git_base.clone()));
        let (runtime, runner) = runtimes::chosen(&config)?;
        Ok(Self::new(config, source, runner, runtime))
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

    /// One turn: refresh the routes and the apps, call `before_claim`, claim (held for `hold` seconds when
    /// given), and run the job.
    fn turn(&self, hold: Option<u64>, before_claim: &mut dyn FnMut()) -> Result<Turn, ApiError> {
        self.sync()?;
        let table = self.last_routes();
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
        let _working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        let lost = AtomicBool::new(false);
        let finished = AtomicBool::new(false);
        let (outcome, worked) = std::thread::scope(|scope| {
            scope.spawn(|| self.keep_renewing(&job, &finished, &lost));
            let mut worked = work::Worked::default();
            let outcome = self.work(&job, &mut worked);
            finished.store(true, Ordering::SeqCst);
            (outcome, worked)
        });
        // The rest of the build's log goes before its outcome, so a failed build has all of its output in place.
        self.ship_logs();
        if lost.load(Ordering::SeqCst) {
            return Ok(Turn::Worked(Done { job: job.id, outcome, reported: false }));
        }
        let fresh = outcome.is_ok() && worked.fresh && worked.skipped.is_none();
        match self.client.report(&job.id, &outcome, worked.warnings, worked.built.clone(), worked.skipped) {
            Ok(()) => {
                // A build made here is kept in the team's bucket, once it is live, for any server that lacks it.
                if fresh {
                    self.keep(&job, worked.built);
                }
                // A ready build may have gone live: tell the router now rather than on the next turn, and
                // stop what it replaced.
                self.sync()?;
                Ok(Turn::Worked(Done { job: job.id, outcome, reported: true }))
            }
            Err(error) if error.code == ErrorCode::Conflict => {
                Ok(Turn::Worked(Done { job: job.id, outcome, reported: false }))
            }
            Err(error) => Err(error),
        }
    }

    /// Calls the crons whose time came round since the last check, for the production builds on this
    /// server (`crons`). The calls run on threads of their own; their handles are returned so a caller can
    /// wait for them, and the agent's loop lets them run. Routes come fresh from the control plane, or from
    /// the last table when it cannot be reached: production cannot move while it is down.
    pub fn run_crons(&self) -> Vec<std::thread::JoinHandle<()>> {
        let now = self.apps.now();
        let Some(window) = self.crons.window(now) else { return Vec::new() };
        let Some(table) = self.client.routes().ok().map(|(table, _)| table).or_else(|| self.last_routes())
        else {
            return Vec::new();
        };
        let due = match self.crons.take(&table, window) {
            Ok(due) => due,
            Err(reason) => {
                eprintln!("{reason}");
                return Vec::new();
            }
        };
        due.into_iter()
            .map(|due| {
                let secret = self.apps.env(&due.project, &due.revision).remove("CRON_SECRET");
                let (crons, notes) = (Arc::clone(&self.crons), self.apps.notes());
                let at = now.as_millis();
                std::thread::spawn(move || {
                    let text = crons.call(&due, secret.as_deref());
                    let line = AgentLogLine {
                        project: due.project,
                        revision: due.revision,
                        process: "cron".to_owned(),
                        at,
                        text,
                    };
                    notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(line);
                })
            })
            .collect()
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
        let fetched = self.refresh_routes();
        let table = match &fetched {
            Ok(table) => Some(table.clone()),
            Err(_) => self.last_routes(),
        };
        for problem in table.map(|table| self.apps.reconcile(&table)).unwrap_or_default() {
            eprintln!("{problem}");
        }
        fetched?;
        self.ship_logs();
        self.ship_metrics();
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
        let bytes = std::fs::read(self.config.data_dir.join("routes.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Writes the control plane's routing table to `<data>/routes.json` for the router, atomically, so the
    /// router never reads half a file. If the control plane cannot be reached, the last table stays, and the
    /// router keeps serving it.
    fn refresh_routes(&self) -> Result<RoutingTable, ApiError> {
        let (table, etag) = self.client.routes()?;
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(&table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        written.map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write routes.json: {e}")))?;
        *self.etag.lock().unwrap_or_else(PoisonError::into_inner) = etag;
        Ok(table)
    }

    /// Builds and launches the job's revision. `warnings` gets what its configuration asked for that Weft
    /// did not do, and `built` the commit it built, whether or not the build then succeeds.
    /// Renews the lease every third of its length until the work is done, or the lease is lost.
    fn keep_renewing(&self, job: &AssignedJob, finished: &AtomicBool, lost: &AtomicBool) {
        let every =
            Duration::from_millis(job.lease_seconds.saturating_mul(1000) / 3).max(Duration::from_millis(100));
        let tick = Duration::from_millis(50).min(every);
        let mut waited = Duration::ZERO;
        while !finished.load(Ordering::SeqCst) {
            std::thread::sleep(tick);
            waited += tick;
            if waited < every {
                continue;
            }
            waited = Duration::ZERO;
            // A failed call is tried again next tick; only an explicit "not yours" ends the renewing.
            if let Err(error) = self.client.renew(&job.id)
                && error.code == ErrorCode::Conflict
            {
                lost.store(true, Ordering::SeqCst);
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

/// Waits `length`, or less if `stop` is set meanwhile.
fn pause(length: Duration, stop: &AtomicBool) {
    let started = std::time::Instant::now();
    while started.elapsed() < length && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50).min(length));
    }
}

fn describe(done: &Done) -> String {
    let what = match &done.outcome {
        Ok(()) => "built".to_owned(),
        Err(reason) => format!("failed: {reason}"),
    };
    if done.reported { what } else { format!("{what} (not reported: the lease was lost)") }
}
