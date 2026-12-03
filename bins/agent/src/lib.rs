//! The agent: claims jobs from the control plane and runs them on this server.
//!
//! One job at a time. A successful build leaves its checkout in `<data>/builds/<project>/<revision>/` and the
//! host-neutral `DeploySpec` it followed in `<revision>.deploy.json` beside it (outside what is served), which
//! is all the router reads. A build with a web process is done only once that process listens (`apps`).
//! While a build runs, a side thread renews its lease well before it runs out; if the control plane says the
//! lease is gone (another server took the job over), the result is not reported, since the control plane
//! would refuse it (`specs/tla/JobLease.tla`).

mod app_ports;
mod apps;
mod client;
pub mod config;
mod crons;
mod held;
mod missing;
mod socket;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{BuildOutputApi, FUNCTION_HOST, VercelJson};
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_adapter_git::GitSource;
use weft_adapter_process::{ProcessRuntime, ShellRunner};
use weft_adapter_system::SystemClock;
use weft_application::{BuildRequest, BuildTools, run_build};
use weft_contracts::{AgentLogLine, ApiError, AssignedJob, ErrorCode, RoutingTable, Work};
use weft_domain::{ConfigKind, DeploySpec, RepoRef, RootDirectory};
use weft_ports::{CommandRunner, ConfigSource, RepoFiles, Runtime, Source};

use crate::apps::Apps;
use crate::client::Client;
pub use crate::config::Config;
use crate::crons::Crons;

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
}

pub struct Agent {
    config: Config,
    client: Client,
    source: Box<dyn Source + Send + Sync>,
    runner: Box<dyn CommandRunner + Send + Sync>,
    apps: Arc<Apps>,
    crons: Arc<Crons>,
    /// The `ETag` of the routing table last written, which a held claim carries (decision 0043).
    etag: Mutex<Option<String>>,
    /// Held while a job is worked on: its build starts the new revision's processes before any routing table
    /// names them, so nothing else reconciles the apps meanwhile (`held`).
    working: Mutex<()>,
    /// Held while log lines are collected and sent, so two threads never send the same lines.
    shipping: Mutex<()>,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent").field("config", &self.config).finish_non_exhaustive()
    }
}

const CONFIGS: [&dyn ConfigSource; 3] = [&BuildOutputApi, &VercelJson, &Procfile];

/// What runs a build's Node functions (decision 0023), written beside a build that has some.
const FUNCTION_HOST_SCRIPT: &str = include_str!("function-host.mjs");

impl Agent {
    pub fn new(
        config: Config,
        source: Box<dyn Source + Send + Sync>,
        runner: Box<dyn CommandRunner + Send + Sync>,
        runtime: Box<dyn Runtime + Send + Sync>,
    ) -> Self {
        let memory_mb = config.memory_mb.or_else(client::memory_on_this_server);
        let folder = missing::folder_id(&config.data_dir);
        let client =
            Client::new(&config.control_plane, &config.token, config.server.as_str(), memory_mb, folder);
        let apps = Arc::new(Apps::new(
            config.data_dir.clone(),
            runtime,
            config.start_timeout,
            Box::new(SystemClock),
        ));
        let crons = Arc::new(Crons::new(config.data_dir.clone(), &config.router));
        let (etag, working, shipping) = (Mutex::default(), Mutex::default(), Mutex::default());
        Self { config, client, source, runner, apps, crons, etag, working, shipping }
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

    /// The agent as it runs on a server: code from git, commands through `sh`, apps as processes (until
    /// the containerd runtime lands: decision 0005).
    pub fn standard(config: Config) -> std::io::Result<Self> {
        let source = Box::new(GitSource::new(config.git_base.clone()));
        let runtime = Box::new(ProcessRuntime::new(config.data_dir.join("run"))?);
        Ok(Self::new(config, source, Box::new(ShellRunner), runtime))
    }

    /// Refreshes the routes and the apps, then claims one job and runs it. `None` when there was nothing
    /// to do. The claim is answered at once: `run_until` is what holds it.
    pub fn run_once(&self) -> Result<Option<Done>, ApiError> {
        Ok(match self.turn(None, &mut || {})? {
            Turn::Worked(done) => Some(done),
            Turn::Changed | Turn::Nothing => None,
        })
    }

    /// One turn: refresh the routes and the apps, call `before_claim`, claim (held for `hold` seconds when
    /// given), and run the job.
    fn turn(&self, hold: Option<u64>, before_claim: &mut dyn FnMut()) -> Result<Turn, ApiError> {
        self.sync()?;
        // A routed revision with no build here (a new data folder) is built again here, from its commit.
        let missing =
            self.last_routes().map(|t| missing::missing(&self.config.data_dir, &t)).unwrap_or_default();
        let etag = self.etag.lock().unwrap_or_else(PoisonError::into_inner).clone();
        before_claim();
        let claimed = self.client.claim(missing, hold.zip(etag))?;
        let Some(job) = claimed.job else {
            return Ok(if claimed.changed { Turn::Changed } else { Turn::Nothing });
        };
        let _working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        let lost = AtomicBool::new(false);
        let finished = AtomicBool::new(false);
        let (outcome, warnings, built) = std::thread::scope(|scope| {
            scope.spawn(|| self.keep_renewing(&job, &finished, &lost));
            let (mut warnings, mut built) = (Vec::new(), None);
            let outcome = self.work(&job, &mut warnings, &mut built);
            finished.store(true, Ordering::SeqCst);
            (outcome, warnings, built)
        });
        if lost.load(Ordering::SeqCst) {
            return Ok(Turn::Worked(Done { job: job.id, outcome, reported: false }));
        }
        match self.client.report(&job.id, &outcome, warnings, built) {
            Ok(()) => {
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
        Ok(())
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
    fn work(
        &self,
        job: &AssignedJob,
        warnings: &mut Vec<String>,
        built: &mut Option<String>,
    ) -> Result<(), String> {
        let Work::Build { project, revision, repo, branch, commit, env, root, production, token } = &job.work;
        let repo = RepoRef::parse(repo).map_err(|e| e.to_string())?;
        let root = RootDirectory::parse(root.as_deref().unwrap_or_default()).map_err(|e| e.to_string())?;
        let builds = self.config.data_dir.join("builds").join(project);
        let workdir = builds.join(revision);
        fresh(&workdir).map_err(|e| format!("cannot prepare {}: {e}", workdir.display()))?;
        let open = |dir: &Path| -> Box<dyn RepoFiles> { Box::new(FsRepo::new(dir)) };
        let tools = BuildTools {
            source: &*self.source,
            runner: &*self.runner,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
        };
        let request = BuildRequest {
            repo: &repo,
            branch,
            commit: commit.as_deref(),
            token: token.as_ref(),
            workdir: &workdir,
            root: root.as_ref(),
            timeout: self.config.build_timeout,
            env,
        };
        let outcome = run_build(&request, &tools);
        built.clone_from(&outcome.commit);
        if let Some(spec) = &outcome.spec {
            warnings.extend(spec.warnings.iter().map(|w| format!("{}: {}: {}", w.file, w.key, w.message)));
        }
        outcome.result?;
        let spec = outcome.spec.unwrap_or_else(|| DeploySpec::empty(ConfigKind::Detected));
        if spec.output.as_ref().is_some_and(|output| !output.functions.is_empty()) {
            let dir = spec
                .root()
                .ok()
                .flatten()
                .map_or_else(|| workdir.clone(), |root| workdir.join(root.as_str()));
            let host = dir.join(FUNCTION_HOST);
            let written = host
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&host, FUNCTION_HOST_SCRIPT));
            written.map_err(|e| format!("built, but could not write the function host: {e}"))?;
        }
        let saved = serde_json::to_vec_pretty(&spec).map_err(|e| e.to_string()).and_then(|json| {
            std::fs::write(builds.join(format!("{revision}.deploy.json")), json).map_err(|e| e.to_string())
        });
        saved.map_err(|e| format!("built, but could not save its deploy spec: {e}"))?;
        self.apps.save_env(project, revision, env)?;
        let replicas = self.apps.replicas_of_live(self.last_routes().as_ref(), project, *production);
        self.apps.launch(project, revision, &spec, replicas)
    }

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

/// An empty directory at `path`, whatever was there before.
fn fresh(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::create_dir_all(path)
}

fn describe(done: &Done) -> String {
    let what = match &done.outcome {
        Ok(()) => "built".to_owned(),
        Err(reason) => format!("failed: {reason}"),
    };
    if done.reported { what } else { format!("{what} (not reported: the lease was lost)") }
}
