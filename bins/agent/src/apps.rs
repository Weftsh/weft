//! The apps on this server: the web and worker processes of every revision the routing table points at.
//!
//! A fresh build's processes start before the build counts as done, and its web process must listen on
//! its `PORT` in time, or the build fails with what the process printed. After that the agent keeps the
//! routed revisions' processes running (restarting any that exited) and stops the rest
//! (`weft_application::plan_processes`), so a new production revision is listening before the old one
//! stops. The router learns where each app listens from `<data>/upstreams.json`.
//!
//! Each revision's variables are kept beside its build (`env_files`), so a process restarted after a crash or a
//! rollback runs with the values it was built with, as on Vercel.
//!
//! Idle apps are frozen and woken as the router asks (`freezing`), from a snapshot where the runtime can take
//! one (`snapshots`); the reconcile loop leaves a frozen app stopped, and forgets snapshots nothing will restore.
//! An app the disk floor stopped (`filled`, decision 0185) stays stopped, with its files, until a deploy.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use weft_application::{plan_processes, wanted_processes};
use weft_contracts::{AgentLogLine, RoutingTable, Upstreams};
use weft_domain::{DeploySpec, Timestamp};
use weft_ports::{Clock, ProcessStatus, Runtime};

#[path = "app_set.rs"]
mod app_set;
#[path = "build_logs.rs"]
pub(crate) mod build_logs;
#[path = "building.rs"]
mod building;
#[path = "caller_ports.rs"]
mod caller_ports;
#[path = "calling.rs"]
mod calling;
#[path = "down.rs"]
mod down;
pub(crate) use down::leave_out_the_unanswered;
#[path = "env_files.rs"]
mod env_files;
#[path = "filled.rs"]
mod filled;
#[path = "freezing.rs"]
mod freezing;
#[path = "last_words.rs"]
mod last_words;
#[path = "limits.rs"]
mod limits;
#[path = "minutes.rs"]
mod minutes;
#[path = "moved.rs"]
mod moved;
#[path = "remembered.rs"]
mod remembered;
#[path = "replicas.rs"]
mod replicas;
#[path = "restarts.rs"]
mod restarts;
#[path = "shipping.rs"]
mod shipping;
#[path = "snapshots.rs"]
mod snapshots;
#[path = "spreads.rs"]
mod spreads;
pub(crate) use spreads::{is_spread, spread_here};
#[path = "starting.rs"]
mod starting;
#[path = "whole_log.rs"]
mod whole_log;

use replicas::{Published, ReplicaState, Retiring};
use restarts::Crashes;

use app_set::AppSet;
use limits::Held;
use snapshots::Snapshots;

pub(crate) struct Apps {
    data_dir: PathBuf,
    runtime: Box<dyn Runtime + Send + Sync>,
    start_timeout: Duration,
    /// Each running web process: its `<project>/<revision>` and its port.
    listening: Mutex<BTreeMap<String, (String, u16)>>,
    /// Those of them the runtime does not list as running, left out of what the router is sent (`down`).
    down: Mutex<BTreeSet<String>>,
    /// How far each process's output has been sent to the control plane.
    sent: Mutex<BTreeMap<String, u64>>,
    /// Which output of each process's that is of.
    outputs: last_words::Outputs,
    clock: Box<dyn Clock + Send + Sync>,
    /// Processes that crashed lately: when each last started, how many crashes in a row, and when it may
    /// start again.
    crashes: Mutex<BTreeMap<String, Crashes>>,
    /// Lines the agent writes itself (how a cron call went), sent with the processes' output.
    notes: Notes,
    /// The apps frozen on this server, kept on disk.
    frozen: AppSet,
    /// The apps the disk floor stopped, kept on disk until no table routes them (decision 0185).
    filled: AppSet,
    /// Their processes' snapshots, where the runtime can take them.
    snapshots: Snapshots,
    /// Held while processes are started or stopped, so launching, reconciling, freezing and waking take
    /// turns.
    changes: Mutex<()>,
    /// How many replicas each app runs (decision 0035).
    replicas: Mutex<BTreeMap<String, ReplicaState>>,
    /// Replicas unpublished and waiting for the router to let go of them.
    retiring: Mutex<BTreeMap<String, Retiring>>,
    /// The generation each web replica was first published in.
    published: Mutex<Published>,
    /// The generation of the last upstreams written.
    generation: Mutex<u64>,
    /// What each app's processes are held to.
    held: Held,
    /// The builds whose logs are being sent.
    pub(crate) build_logs: build_logs::BuildLogs,
    /// Whether the runtime could not tell what runs when it was last asked (`listed`).
    unlisted: AtomicBool,
    /// What each app did by the minute, and what of it was sent (decision 0054).
    minutes: Mutex<minutes::Ledger>,
    /// Keeps apps.json, one save at a time.
    keeper: remembered::Keeper,
    /// The apps a move keeps from running here (`moved`).
    held_back: Mutex<BTreeSet<String>>,
    /// The revision a job builds here, which no routing table names yet (`building`).
    building: Mutex<Option<String>>,
    /// What provides the runtime each app's build ran on (decision 0090); none: apps use the server's own.
    toolchains: Option<Arc<dyn weft_ports::Toolchains>>,
    /// The ports each revision's calls to its team's other apps reach the router on (decision 0167).
    callers: caller_ports::Callers,
}

/// Lines the agent writes into a project's logs, from any thread.
pub(crate) type Notes = Arc<Mutex<Vec<AgentLogLine>>>;

impl Apps {
    pub(crate) fn new(
        data_dir: PathBuf,
        runtime: Box<dyn Runtime + Send + Sync>,
        start_timeout: Duration,
        clock: Box<dyn Clock + Send + Sync>,
    ) -> Self {
        // What the agent before this one ran and sent: its processes are taken over as they are.
        let remembered = remembered::load(&data_dir);
        Self {
            frozen: AppSet::load(&data_dir, "frozen.json"),
            filled: AppSet::load(&data_dir, "filled-disk.json"),
            callers: caller_ports::Callers::load(&data_dir),
            snapshots: Snapshots::new(&data_dir),
            changes: Mutex::new(()),
            data_dir,
            runtime,
            start_timeout,
            listening: Mutex::new(remembered.listening),
            down: Mutex::default(),
            sent: Mutex::new(remembered.sent),
            outputs: last_words::Outputs::default(),
            replicas: Mutex::new(remembered.replicas),
            retiring: Mutex::default(),
            published: Mutex::default(),
            generation: Mutex::new(0),
            held: Held::default(),
            clock,
            crashes: Mutex::default(),
            notes: Notes::default(),
            build_logs: build_logs::BuildLogs::default(),
            unlisted: AtomicBool::new(false),
            minutes: Mutex::default(),
            keeper: remembered::Keeper::default(),
            held_back: Mutex::default(),
            building: Mutex::default(),
            toolchains: None,
        }
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// Where the agent's own lines for the logs go.
    pub(crate) fn notes(&self) -> Notes {
        Arc::clone(&self.notes)
    }

    pub(crate) fn set_clock(&mut self, clock: Box<dyn Clock + Send + Sync>) {
        self.clock = clock;
    }

    pub(crate) fn set_toolchains(&mut self, toolchains: Arc<dyn weft_ports::Toolchains>) {
        self.toolchains = Some(toolchains);
    }

    /// What provides the runtime each build and app runs on, where this server provides one.
    pub(crate) fn toolchains(&self) -> Option<&dyn weft_ports::Toolchains> {
        self.toolchains.as_deref()
    }

    fn listening(&self) -> MutexGuard<'_, BTreeMap<String, (String, u16)>> {
        self.listening.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn replica_states(&self) -> MutexGuard<'_, BTreeMap<String, ReplicaState>> {
        self.replicas.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn retiring_now(&self) -> MutexGuard<'_, BTreeMap<String, Retiring>> {
        self.retiring.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn published_at(&self) -> MutexGuard<'_, Published> {
        self.published.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a fresh build's processes. If one cannot start, or the web process does not listen in time,
    /// all of them are stopped and the reason is the build's failure.
    /// `replicas` of its web process, each healthy before the build counts as ready: as many as the revision it
    /// replaces runs, so a rolling deploy meets the same load with the same capacity.
    /// `production` says whose limits they are held to until the routing table says; a spread runs its web alone.
    /// `progress` is the build's log, when this launch is part of a build job: health and cutover markers go there
    /// (decision 0224).
    pub(crate) fn launch(
        &self,
        (project, revision): (&str, &str),
        spec: &DeploySpec,
        replicas: u32,
        production: bool,
        spread: bool,
        progress: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_stopped(project, revision) {
            return Err(format!(
                "{project}/{revision} was stopped for filling this server's disk: deploy again"
            ));
        }
        let key = Upstreams::key(project, revision);
        self.held.launched(key.clone(), production);
        self.replica_states().insert(key, ReplicaState { count: replicas.max(1), ..ReplicaState::default() });
        let mut wanted = wanted_processes([(project, revision, spec)], |_, _| replicas.max(1));
        wanted.retain(|wanted| wanted.is_web() || !spread);
        for process in &wanted {
            if let Err(reason) = self.start_reporting(process, progress) {
                for started in &wanted {
                    self.stop(&started.id);
                }
                return Err(reason);
            }
        }
        if let Some(log) = progress {
            crate::work::say(log, "weft:progress step=health done");
            crate::work::say(log, "weft:progress step=cutover");
        }
        self.write_upstreams().map(|_| ())
    }

    /// Runs what the routing table points at and nothing else, leaving frozen and stopped apps, and the revision
    /// being built, as they are. Returns what went wrong, for the log; a process that cannot start is tried again next
    /// time. Its caller holds `changes` (`keep_routed`).
    fn reconcile(&self, table: &RoutingTable) -> Vec<String> {
        let routed: BTreeSet<(&str, &str)> =
            table.every_route().map(|r| (r.project.as_str(), r.revision.as_str())).collect();
        let mut problems = Vec::new();
        let keys = routed.iter().map(|(project, revision)| Upstreams::key(project, revision));
        let keys = keys.chain(self.being_built()).collect();
        for kept in [&self.frozen, &self.filled] {
            if let Err(reason) = kept.keep_only(&keys) {
                problems.push(reason);
            }
        }
        let frozen =
            |id: &str| split_id(id).is_some_and(|(project, revision, _)| self.is_frozen(project, revision));
        let forget = |id: &str| self.runtime.forget_snapshot(id).map_err(|e| e.to_string());
        problems.extend(self.snapshots.clean_up(frozen, forget));
        // An app moving here runs once it has arrived, and one leaving stops once the router lets go of it.
        let held_back = crate::moves::held_back(table);
        // A revision built on another server has no deploy spec here, and nothing to run here.
        let specs: Vec<(&str, &str, DeploySpec)> = routed
            .into_iter()
            .filter(|(project, revision)| {
                !self.is_frozen(project, revision) && !self.is_stopped(project, revision)
            })
            .filter(|(project, revision)| {
                let key = Upstreams::key(project, revision);
                !held_back.contains(&key) && !self.builds(&key)
            })
            .filter_map(|(project, revision)| Some((project, revision, self.spec(project, revision)?)))
            .collect();
        self.hold_back(held_back);
        let routed_keys: BTreeSet<String> = specs.iter().map(|(p, r, _)| Upstreams::key(p, r)).collect();
        let web_apps: BTreeSet<String> = specs
            .iter()
            .filter(|(_, _, spec)| spec.web().is_some())
            .map(|(p, r, _)| Upstreams::key(p, r))
            .collect();
        let load = self.read_load();
        self.scale(table, &web_apps, load.as_ref());
        let mut wanted =
            wanted_processes(specs.iter().map(|(p, r, spec)| (*p, *r, spec)), |p, r| self.replicas_of(p, r));
        // A spread's crons, workers and jobs run at its home (decision 0178).
        spreads::web_alone(&mut wanted, &spread_here(table));
        // Not told what runs, nothing is taken for gone: each app runs on, and is sent to, as it was.
        let Some(actual) = self.listed() else { return problems };
        // What went is no longer sent to, while it starts again below.
        if self.follow_running(&actual)
            && let Err(reason) = self.write_upstreams()
        {
            problems.push(reason);
        }
        let plan = plan_processes(&wanted, &self.beside_the_build(&actual));
        let raised = self.held.follow(table, &keys);
        for process in wanted.iter().filter(|w| !plan.start.contains(&w.id)) {
            let key = Upstreams::key(&process.project, &process.revision);
            if raised.contains(&key)
                && let Err(e) = self.runtime.limit(&process.id, self.held.limits(&key))
            {
                problems.push(e.to_string());
            }
        }
        // Out of service the way `specs/tla/Replicas.tla` holds safe: unpublished, then stopped once drained.
        for id in &plan.stop {
            self.retire(id, &routed_keys, load.as_ref());
            self.crashes.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
        }
        self.finish_retiring(load.as_ref());
        let starting = wanted.iter().filter(|w| plan.start.contains(&w.id));
        problems.extend(self.follow_calls(table, &keys, starting.map(|w| w.revision.as_str())));
        for process in wanted.iter().filter(|w| plan.start.contains(&w.id)) {
            let exited =
                actual.iter().any(|(id, s)| *id == process.id && matches!(s, ProcessStatus::Exited { .. }));
            if !self.may_restart(&process.id, exited) {
                continue;
            }
            if let Err(reason) = self.start(process) {
                problems.push(format!("{}: {reason}", process.id));
            }
        }
        if let Err(reason) = self.write_upstreams() {
            problems.push(reason);
        }
        problems
    }

    pub(crate) fn spec(&self, project: &str, revision: &str) -> Option<DeploySpec> {
        let path = self.data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"));
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    /// Leaves every app running when this agent stops, for the next one to take over (an upgrade).
    pub(crate) fn hand_over(&self) {
        self.remember();
        self.runtime.hand_over();
    }

    /// Keeps the ports and how far output was sent, for the next agent here.
    fn remember(&self) {
        let snapshot = || remembered::Remembered {
            listening: self.listening().clone(),
            sent: self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            replicas: self.replica_states().clone(),
        };
        if let Err(error) = self.keeper.save(&self.data_dir, snapshot) {
            tracing::error!(%error, "what the next agent takes over was not kept");
        }
    }

    /// Tells the router where each app's healthy replicas listen, none the runtime has not listed running (`down`);
    /// the generation written, which grows with every write so the
    /// agent can tell when the router has loaded it.
    fn write_upstreams(&self) -> Result<u64, String> {
        let generation = {
            let mut last = self.generation.lock().unwrap_or_else(PoisonError::into_inner);
            *last = (*last + 1).max(self.clock.now().as_millis());
            *last
        };
        let down = self.down().clone();
        let mut listening = self.listening().clone();
        listening.retain(|id, _| !down.contains(id));
        let mut upstreams: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (key, port) in listening.values() {
            upstreams.entry(key.clone()).or_default().push(format!("127.0.0.1:{port}"));
        }
        {
            let mut published = self.published_at();
            published.retain(|id, _| listening.contains_key(id));
            for id in listening.keys() {
                published.entry(id.clone()).or_insert(generation);
            }
        }
        down::send(&self.data_dir, &Upstreams { upstreams, generation, filled_disk: self.stopped_apps() })?;
        Ok(generation)
    }
}

/// `<project>.<revision>.<service>` into its parts.
fn split_id(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, '.');
    Some((parts.next()?, parts.next()?, parts.next()?))
}
