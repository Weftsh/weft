//! The apps on this server: the web and worker processes of every revision the routing table points at.
//!
//! A fresh build's processes start before the build counts as done, and its web process must listen on
//! its `PORT` in time, or the build fails with what the process printed. After that the agent keeps the
//! routed revisions' processes running (restarting any that exited) and stops the rest
//! (`weft_application::plan_processes`), so a new production revision is listening before the old one
//! stops. The router learns where each app listens from `<data>/upstreams.json`.
//!
//! Each revision's variables (the project's, for its environment, when it was built) are kept beside its
//! build in `<revision>.env.json`, readable by the agent's user only, so a process restarted after a crash
//! or a rollback runs with the values it was built with, as on Vercel.
//!
//! Idle apps are frozen and woken as the router asks (`freezing`); the reconcile loop leaves a frozen app
//! stopped.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_application::{WantedProcess, plan_processes, wanted_processes};
use weft_contracts::{AgentLogLine, RoutingTable, Upstreams};
use weft_domain::{DeploySpec, Timestamp};
use weft_ports::{Clock, ProcessSpec, ProcessStatus, Runtime};

#[path = "freezing.rs"]
mod freezing;
#[path = "limits.rs"]
mod limits;
#[path = "remembered.rs"]
mod remembered;
#[path = "replicas.rs"]
mod replicas;
#[path = "restarts.rs"]
mod restarts;
#[path = "shipping.rs"]
mod shipping;

use replicas::{Published, ReplicaState, Retiring};
use restarts::Crashes;

use freezing::FrozenApps;
use limits::Held;

pub(crate) struct Apps {
    data_dir: PathBuf,
    runtime: Box<dyn Runtime + Send + Sync>,
    start_timeout: Duration,
    /// Each running web process: its `<project>/<revision>` and its port.
    listening: Mutex<BTreeMap<String, (String, u16)>>,
    /// How far each process's output has been sent to the control plane.
    sent: Mutex<BTreeMap<String, u64>>,
    clock: Box<dyn Clock + Send + Sync>,
    /// Processes that crashed lately: when each last started, how many crashes in a row, and when it may
    /// start again.
    crashes: Mutex<BTreeMap<String, Crashes>>,
    /// Lines the agent writes itself (how a cron call went), sent with the processes' output.
    notes: Notes,
    /// The apps frozen on this server, kept on disk.
    frozen: FrozenApps,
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
            frozen: FrozenApps::load(&data_dir),
            changes: Mutex::new(()),
            data_dir,
            runtime,
            start_timeout,
            listening: Mutex::new(remembered.listening),
            sent: Mutex::new(remembered.sent),
            replicas: Mutex::new(remembered.replicas),
            retiring: Mutex::default(),
            published: Mutex::default(),
            generation: Mutex::new(0),
            held: Held::default(),
            clock,
            crashes: Mutex::default(),
            notes: Notes::default(),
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
    /// `production` says whose limits they are held to until the routing table says.
    pub(crate) fn launch(
        &self,
        project: &str,
        revision: &str,
        spec: &DeploySpec,
        replicas: u32,
        production: bool,
    ) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let key = Upstreams::key(project, revision);
        self.held.launched(key.clone(), production);
        self.replica_states().insert(key, ReplicaState { count: replicas.max(1), ..ReplicaState::default() });
        let wanted = wanted_processes([(project, revision, spec)], |_, _| replicas.max(1));
        for process in &wanted {
            if let Err(reason) = self.start(process) {
                for started in &wanted {
                    self.stop(&started.id);
                }
                return Err(reason);
            }
        }
        self.write_upstreams().map(|_| ())
    }

    /// Runs what the routing table points at and nothing else, leaving frozen apps stopped. Returns what
    /// went wrong, for the log; a process that cannot start is tried again next time.
    pub(crate) fn reconcile(&self, table: &RoutingTable) -> Vec<String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let routed: BTreeSet<(&str, &str)> =
            table.routes.iter().map(|r| (r.project.as_str(), r.revision.as_str())).collect();
        let mut problems = Vec::new();
        let keys = routed.iter().map(|(project, revision)| Upstreams::key(project, revision)).collect();
        if let Err(reason) = self.frozen.keep_only(&keys) {
            problems.push(reason);
        }
        // A revision built on another server has no deploy spec here, and nothing to run here.
        let specs: Vec<(&str, &str, DeploySpec)> = routed
            .into_iter()
            .filter(|(project, revision)| !self.is_frozen(project, revision))
            .filter_map(|(project, revision)| Some((project, revision, self.spec(project, revision)?)))
            .collect();
        let routed_keys: BTreeSet<String> = specs.iter().map(|(p, r, _)| Upstreams::key(p, r)).collect();
        let web_apps: BTreeSet<String> = specs
            .iter()
            .filter(|(_, _, spec)| spec.web().is_some())
            .map(|(p, r, _)| Upstreams::key(p, r))
            .collect();
        let load = self.read_load();
        self.scale(table, &web_apps, load.as_ref());
        let wanted =
            wanted_processes(specs.iter().map(|(p, r, spec)| (*p, *r, spec)), |p, r| self.replicas_of(p, r));
        let actual = self.runtime.processes();
        let plan = plan_processes(&wanted, &actual);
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

    /// Keeps a revision's variables for its processes, written atomically and readable by this user only.
    pub(crate) fn save_env(
        &self,
        project: &str,
        revision: &str,
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let path = self.env_file(project, revision);
        let temp = path.with_extension("json.tmp");
        let written = serde_json::to_vec(env).map_err(std::io::Error::other).and_then(|json| {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            std::io::Write::write_all(&mut options.open(&temp)?, &json)?;
            std::fs::rename(&temp, &path)
        });
        written.map_err(|e| format!("cannot keep the build's variables: {e}"))
    }

    pub(crate) fn env(&self, project: &str, revision: &str) -> BTreeMap<String, String> {
        std::fs::read(self.env_file(project, revision))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn env_file(&self, project: &str, revision: &str) -> PathBuf {
        self.data_dir.join("builds").join(project).join(format!("{revision}.env.json"))
    }

    fn spec(&self, project: &str, revision: &str) -> Option<DeploySpec> {
        let path = self.data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"));
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    fn start(&self, process: &WantedProcess) -> Result<(), String> {
        let port = if process.is_web() {
            let taken: BTreeSet<u16> = self.listening().values().map(|(_, port)| *port).collect();
            Some(crate::app_ports::pick(&taken)?)
        } else {
            None
        };
        let mut env = self.env(&process.project, &process.revision);
        if let Some(port) = port {
            env.insert("PORT".to_owned(), port.to_string());
        }
        let checkout = self.data_dir.join("builds").join(&process.project).join(&process.revision);
        let root = self.spec(&process.project, &process.revision).map(|spec| spec.root()).transpose();
        let root = root.map_err(|e| format!("not starting {}: {e}", process.id))?.flatten();
        let spec = ProcessSpec {
            id: process.id.clone(),
            command: process.service.command.clone(),
            dir: root.map_or_else(|| checkout.clone(), |root| checkout.join(root.as_str())),
            build: checkout,
            env: env.into_iter().collect(),
            limits: self.held.limits(&Upstreams::key(&process.project, &process.revision)),
        };
        self.runtime.start(&spec).map_err(|e| e.to_string())?;
        // A started process begins a new output.
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).remove(&process.id);
        let Some(port) = port else { return Ok(()) };
        if let Err(reason) = self.wait_until_listening(&process.id, port) {
            self.stop(&process.id);
            return Err(reason);
        }
        let key = Upstreams::key(&process.project, &process.revision);
        self.listening().insert(process.id.clone(), (key, port));
        self.remember();
        Ok(())
    }

    /// Leaves every app running when this agent stops, for the next one to take over (an upgrade).
    pub(crate) fn hand_over(&self) {
        self.remember();
        self.runtime.hand_over();
    }

    /// Keeps the ports and how far output was sent, for the next agent here.
    fn remember(&self) {
        let remembered = remembered::Remembered {
            listening: self.listening().clone(),
            sent: self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            replicas: self.replica_states().clone(),
        };
        if let Err(reason) = remembered::save(&self.data_dir, &remembered) {
            eprintln!("{reason}");
        }
    }

    fn stop(&self, id: &str) {
        self.listening().remove(id);
        self.retiring_now().remove(id);
        if let Err(error) = self.runtime.stop(id) {
            eprintln!("{error}");
        }
    }

    /// Waits for a web process to accept connections on its port; fails, with its output, if it exits
    /// first or takes longer than the start timeout.
    fn wait_until_listening(&self, id: &str, port: u16) -> Result<(), String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let started = Instant::now();
        loop {
            if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
                return Ok(());
            }
            let exited = self.runtime.processes().into_iter().find_map(|(found, status)| match status {
                ProcessStatus::Exited { code, output_tail } if found == id => Some((code, output_tail)),
                _ => None,
            });
            if let Some((code, output)) = exited {
                let code = code.map_or_else(String::new, |code| format!(" with code {code}"));
                return Err(format!("the web process exited{code} before listening on its PORT:\n{output}"));
            }
            if started.elapsed() >= self.start_timeout {
                let output = self.runtime.output_tail(id);
                return Err(format!(
                    "the web process did not listen on its PORT ({port}) within {}s:\n{output}",
                    self.start_timeout.as_secs()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Tells the router where each app listens, atomically, so it never reads half a file.
    /// Tells the router where each app's healthy replicas listen; the generation written, which grows with
    /// every write so the agent can tell when the router has loaded it.
    fn write_upstreams(&self) -> Result<u64, String> {
        let generation = {
            let mut last = self.generation.lock().unwrap_or_else(PoisonError::into_inner);
            *last = (*last + 1).max(self.clock.now().as_millis());
            *last
        };
        let listening = self.listening().clone();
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
        let upstreams = Upstreams { upstreams, generation };
        let written = serde_json::to_vec_pretty(&upstreams).map_err(std::io::Error::other).and_then(|json| {
            std::fs::create_dir_all(&self.data_dir)?;
            let temp = self.data_dir.join(".upstreams.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.data_dir.join("upstreams.json"))
        });
        written.map_err(|e| format!("cannot write upstreams.json: {e}"))?;
        Ok(generation)
    }
}

/// `<project>.<revision>.<service>` into its parts.
fn split_id(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, '.');
    Some((parts.next()?, parts.next()?, parts.next()?))
}
