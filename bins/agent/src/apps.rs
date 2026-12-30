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

use weft_application::wanted_processes;
use weft_contracts::{AgentLogLine, Upstreams};
use weft_domain::{AppLimits, DeploySpec, ServiceId, Timestamp};
use weft_ports::{Clock, Runtime};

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
pub(crate) use calling::command_services::AsTheApp;
#[path = "claims.rs"]
mod claims;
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
pub(crate) use last_words::keep_end;
#[path = "left.rs"]
pub(crate) mod left;
#[path = "limits.rs"]
mod limits;
#[path = "minutes.rs"]
mod minutes;
#[path = "moved.rs"]
mod moved;
#[path = "over_memory.rs"]
mod over_memory;
#[path = "over_memory_kept.rs"]
mod over_memory_kept;
#[path = "reconciling.rs"]
mod reconciling;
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
#[path = "turns.rs"]
mod turns;
pub(crate) use turns::Turns;
#[path = "upstreams.rs"]
mod upstreams;
#[path = "whole_log.rs"]
mod whole_log;

use replicas::{Published, ReplicaState, Retiring};
use restarts::Crashes;

use app_set::AppSet;
use left::Left;
use limits::Held;
use snapshots::Snapshots;

use crate::said::Said;
use crate::services::ports::Ports;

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
    /// When it was last said that a minute of the access log cannot be read, in milliseconds (`shipping`).
    said_unread: Mutex<Option<u64>>,
    /// What was said lately of failures that last (`said`).
    pub(crate) said: Said,
    clock: Box<dyn Clock + Send + Sync>,
    /// Processes that crashed lately: when each last started, how many crashes in a row, and when it may
    /// start again.
    crashes: Mutex<BTreeMap<String, Crashes>>,
    /// What of each process was stopped for memory, and told of.
    memory: over_memory::Watch,
    /// How often each app went over its memory lately.
    went_over: Mutex<over_memory_kept::Kept>,
    /// Lines the agent writes itself (how a cron call went), sent with the processes' output.
    notes: Notes,
    /// The apps frozen on this server, kept on disk.
    frozen: AppSet,
    /// The apps the disk floor stopped, kept on disk until no table routes them (decision 0185).
    filled: AppSet,
    /// Their processes' snapshots, where the runtime can take them.
    snapshots: Snapshots,
    /// Taken while an app's processes are started or stopped, so its launch, its freeze, its wake and the rest take
    /// turns.
    turns: turns::Turns,
    /// Held while the house is kept (`reconcile`), by one thread at a time.
    keeping: Mutex<()>,
    /// The ports of the turns under way.
    claims: claims::Claims,
    /// How many replicas each app runs (decision 0035).
    replicas: Mutex<BTreeMap<String, ReplicaState>>,
    /// Replicas unpublished and waiting for the router to let go of them.
    retiring: Mutex<BTreeMap<String, Retiring>>,
    /// The generation each web replica was first published in.
    published: Mutex<Published>,
    /// The last upstreams written.
    table: Mutex<upstreams::Table>,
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
    /// The apps a move keeps from running here (`moved`), from the start as the last table said.
    held_back: Mutex<BTreeSet<String>>,
    /// The stops of projects the last table named (`stopped`), from the start as those a move keeps from running are.
    stops: Mutex<BTreeSet<crate::stopped::Stop>>,
    /// The revision a job builds here, which no routing table names yet (`building`).
    building: Mutex<Option<String>>,
    /// The last revision built here, and whether as production's.
    built_as: Mutex<Option<(String, bool)>>,
    /// What provides the runtime each app's build ran on (decision 0090); none: apps use the server's own.
    toolchains: Option<Arc<dyn weft_ports::Toolchains>>,
    /// The ports each revision's calls to its team's other apps reach the router on (decision 0167), and those it
    /// reaches its services on (decision 2051).
    callers: caller_ports::Callers,
    /// The port each of the team's services has here, and which of them listen.
    services: Ports,
}

/// Lines the agent writes into a project's logs, from any thread.
pub(crate) type Notes = Arc<Mutex<Vec<AgentLogLine>>>;

impl Apps {
    /// The apps in `data_dir`, whose files a test knows can be read.
    #[cfg(test)]
    pub(crate) fn new(
        data_dir: PathBuf,
        runtime: Box<dyn Runtime + Send + Sync>,
        start_timeout: Duration,
        clock: Box<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::taking_over(Left::read(data_dir).unwrap(), runtime, start_timeout, clock)
    }

    /// The apps the agent before this one `left`: its processes are taken over as they are.
    pub(crate) fn taking_over(
        left: Left,
        runtime: Box<dyn Runtime + Send + Sync>,
        start_timeout: Duration,
        clock: Box<dyn Clock + Send + Sync>,
    ) -> Self {
        let Left { data_dir, remembered, frozen, filled, callers, services } = left;
        // And the table it wrote last: a wake may come before this one's first look at it.
        let table = crate::last_routes(&data_dir).unwrap_or_default();
        Self {
            frozen,
            filled,
            callers,
            services,
            snapshots: Snapshots::new(&data_dir),
            turns: turns::Turns::default(),
            keeping: Mutex::default(),
            claims: claims::Claims::default(),
            data_dir,
            runtime,
            start_timeout,
            listening: Mutex::new(remembered.listening),
            down: Mutex::default(),
            sent: Mutex::new(remembered.sent),
            said_unread: Mutex::default(),
            said: Said::default(),
            outputs: last_words::Outputs::default(),
            replicas: Mutex::new(remembered.replicas),
            retiring: Mutex::default(),
            published: Mutex::default(),
            table: Mutex::default(),
            held: Held::at_start(&table),
            clock,
            crashes: Mutex::default(),
            memory: over_memory::Watch::new(remembered.memory),
            went_over: Mutex::new(remembered.over_memory),
            notes: Notes::default(),
            build_logs: build_logs::BuildLogs::default(),
            unlisted: AtomicBool::new(false),
            minutes: Mutex::default(),
            keeper: remembered::Keeper::default(),
            held_back: Mutex::new(crate::moves::held_back(&table)),
            stops: Mutex::new(crate::stopped::Stop::all_of(&table)),
            building: Mutex::default(),
            built_as: Mutex::default(),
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

    /// Where a service's own thread says that it listens, ended or was removed.
    pub(crate) fn service_ports(&self) -> &Ports {
        &self.services
    }

    /// What a service's own thread starts it with, and asks whether it runs.
    pub(crate) fn runtime(&self) -> &(dyn Runtime + Send + Sync) {
        &*self.runtime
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
    /// They are held to `limits` until a routing table names them; a spread runs its web alone.
    /// `progress` is the build's log, when this launch is part of a build job: health and cutover markers go there
    /// (decision 0224).
    pub(crate) fn launch(
        &self,
        (project, revision): (&str, &str),
        spec: &DeploySpec,
        replicas: u32,
        limits: AppLimits,
        spread: bool,
        progress: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let key = Upstreams::key(project, revision);
        let _turn = self.turns.of(&key);
        if self.is_stopped(project, revision) {
            return Err(format!(
                "{project}/{revision} was stopped for filling this server's disk: deploy again"
            ));
        }
        self.held.launched(key.clone(), limits);
        self.replica_states()
            .insert(key.clone(), ReplicaState { count: replicas.max(1), ..ReplicaState::default() });
        let mut wanted = wanted_processes([(project, revision, spec)], |_, _| replicas.max(1));
        wanted.retain(|wanted| wanted.is_web() || !spread);
        for process in &wanted {
            if let Err(reason) = self.start_reporting(process, progress) {
                for started in &wanted {
                    self.stop(&started.id);
                }
                self.unpublish(&key);
                return Err(reason);
            }
        }
        if let Some(log) = progress {
            crate::work::say(log, "weft:progress step=health done");
            crate::work::say(log, "weft:progress step=cutover");
        }
        self.write_upstreams().map(|_| ())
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
}

/// Whether process `id` is one of the team's services', which runs under the service's own id (decision 2051). An app's has
/// dots in it (`split_id`), which no service's id can have, so no process is both.
fn is_service(id: &str) -> bool {
    ServiceId::parse(id).is_ok()
}

/// `<project>.<revision>.<service>` into its parts.
fn split_id(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, '.');
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The app process `id` is of, as `<project>/<revision>`.
fn app_of(id: &str) -> Option<String> {
    split_id(id).map(|(project, revision, _)| Upstreams::key(project, revision))
}

#[cfg(test)]
#[path = "beside_a_service_tests.rs"]
mod beside_a_service_tests;
