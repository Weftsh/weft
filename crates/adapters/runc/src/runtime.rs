//! The containers' lifecycle, by runc's command line. Each is made from a bundle (`<dir>/bundles/<id>`: its
//! `config.json` and an empty root), run detached with its output in `<dir>/<id>.log`, and known to runc under
//! `<dir>/state`. Containers outlive the agent, so an agent started after an upgrade or a crash takes over
//! those an earlier one recorded (`<dir>/<id>.fingerprint`: what each was started as), keeps any started the
//! same way again, and replaces the rest. Dropping the runtime stops them, unless it handed them over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_os::output;
use weft_ports::{
    CommandOutcome, HeldTo, MemoryStops, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage,
};

use crate::cli::{self, Engine, Oci};
use crate::config::fingerprint;
use crate::delegation;
use crate::held_to;
use crate::host::{self, Host};
use crate::network;
use crate::service_commands::{self, Commands};
use crate::services;
use crate::taken_over;
use crate::usage;

/// How long an app gets to stop after `TERM` before it is killed.
const GRACE: Duration = Duration::from_secs(5);
#[derive(Debug)]
pub struct RuncRuntime {
    pub(crate) dir: PathBuf,
    pub(crate) host: Host,
    /// The cgroup each container's own is made in, which holds it to its limits (`/weft` where the agent is root,
    /// the one systemd handed it otherwise), or why there is none.
    pub(crate) cgroups: Result<String, String>,
    pub(crate) passed: Vec<(String, String)>,
    pub(crate) certificates: Vec<PathBuf>,
    /// The containers this runtime started or took over.
    known: Mutex<BTreeSet<String>>,
    /// What the runtime service pinned each container's folders to (decision 0132, `sources`).
    pub(crate) sources: Mutex<BTreeMap<String, crate::sources::Pinned>>,
    /// The commands it runs in its services.
    pub(crate) commands: Commands,
    /// Set by `hand_over`: dropping stops nothing.
    handed_over: AtomicBool,
    /// Whether CRIU can snapshot containers here, and why not (`snapshot::probe`).
    pub(crate) snapshots: Result<(), String>,
    /// Its engine, runc or gVisor's runsc (decision 0107), and where it keeps what that knows of its containers.
    pub(crate) oci: Oci,
}

impl RuncRuntime {
    /// A runtime keeping its containers' bundles, output and records in `dir` (created if missing), their
    /// cgroups under `cgroups` (`/weft`) when the agent is root, and in the cgroup systemd handed it otherwise.
    /// Fails when runc cannot be run here.
    pub fn new(dir: impl Into<PathBuf>, cgroups: &str) -> std::io::Result<Self> {
        Self::with_engine(dir, cgroups, Engine::Runc)
    }

    /// The same, its containers made by `engine` (decision 0107). Fails when that cannot be run here.
    pub fn with_engine(dir: impl Into<PathBuf>, cgroups: &str, engine: Engine) -> std::io::Result<Self> {
        let dir = dir.into();
        cli::usable(&engine, cgroups)?;
        std::fs::create_dir_all(dir.join("state"))?;
        std::fs::create_dir_all(dir.join("bundles"))?;
        let host = Host::probe(&dir);
        // Root agent (no weft-runtime): upgrade pasta before taking apps over (decision 0202). Live pasta is left
        // running; take_over restarts each container whose binary was replaced (decision 0207).
        if host.root {
            let _upgraded = crate::network::ensure_keeps_tcp_alive().map_err(std::io::Error::other)?;
        }
        let (passed, certificates) = host::passed();
        let runtime = Self {
            snapshots: crate::snapshot::probe(host.root, &engine),
            oci: Oci { engine, state: cli::state(&dir), rootless: !host.root },
            cgroups: delegation::parent(&host, cgroups.trim_end_matches('/'), ""),
            host,
            passed,
            certificates,
            known: Mutex::default(),
            sources: Mutex::default(),
            commands: Commands::default(),
            handed_over: AtomicBool::new(false),
            dir,
        };
        runtime.take_over().map_err(std::io::Error::other)?;
        Ok(runtime)
    }

    /// Whether containers are held to their limits, and why not: an agent that is neither root nor handed a
    /// cgroup of its own cannot.
    pub fn limits(&self) -> Result<(), String> {
        self.cgroups.as_ref().map(drop).map_err(Clone::clone)
    }

    pub(crate) fn known(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What its containers are made with.
    pub fn engine(&self) -> &Engine {
        &self.oci.engine
    }

    pub(crate) fn runc(&self) -> Command {
        self.oci.command()
    }

    /// Runs its engine, answering what it printed, or what it said went wrong.
    pub(crate) fn call<const N: usize>(&self, args: [&str; N]) -> Result<String, String> {
        self.oci.call(&args)
    }

    pub(crate) fn bundle(&self, id: &str) -> PathBuf {
        self.dir.join("bundles").join(id)
    }

    pub(crate) fn log(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.log"))
    }

    pub(crate) fn record(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.fingerprint"))
    }

    /// Every container runc knows here, with its status (`running`, `stopped`, `created`, `paused`).
    fn list(&self) -> Result<BTreeMap<String, String>, String> {
        self.oci.list()
    }

    pub(crate) fn status(&self, id: &str) -> Option<String> {
        let json = self.call(["state", id]).ok()?;
        let state: serde_json::Value = serde_json::from_str(&json).ok()?;
        Some(state.get("status")?.as_str()?.to_owned())
    }

    /// Takes over what an earlier runtime here recorded, held to its limits and its network refusing what a network made
    /// now refuses (`network::refuse_again`); a container it did not record is removed. A container whose pasta still
    /// maps a replaced binary (package upgraded under it) is stopped cleanly so the agent starts it again with the new
    /// pasta — never a bare `pkill` of every pasta at once (decision 0207). Fails, touching none, when the engine will
    /// not say which there are: taken for none, each would be stopped and made again as the agent next looked. The checks
    /// earlier ones left are no apps, and go first.
    fn take_over(&self) -> Result<(), String> {
        self.remove_left_checks();
        for id in self.oci.list_at_start()?.into_keys() {
            if self.record(&id).exists() && delegation::held(self, &id) && taken_over::runs_on(self, &id) {
                self.known().insert(id);
            } else {
                drop(self.halt(&id));
            }
        }
        self.remove_left_outputs();
        Ok(())
    }

    /// Removes what is kept of a container that runs no more: its bundle, its records and its output, which would
    /// otherwise stay on the disk for every revision this server ever ran.
    pub(crate) fn forget(&self, id: &str) {
        drop(weft_folders::remove(&self.bundle(id)));
        drop(std::fs::remove_file(self.record(id)));
        drop(std::fs::remove_file(self.log(id)));
        held_to::forget(self, id);
    }

    /// Removes the outputs releases before this one left of the containers they stopped: every one with no container
    /// taken over and no record, which a frozen app's snapshot is restored by.
    fn remove_left_outputs(&self) {
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".log")) else { continue };
            if !self.known().contains(id) && !self.record(id).exists() {
                drop(std::fs::remove_file(entry.path()));
            }
        }
    }

    /// `TERM` (`INT` for a service), `KILL` after the grace period, then the container is deleted with its cgroup. While
    /// runc does not say how it stands, it may still be ending.
    fn halt(&self, id: &str) -> Result<(), String> {
        let ending = services::ending(&self.bundle(id));
        if ending.is_some() {
            // One that does not end is in the container, and ends with it.
            drop(service_commands::end(self, id, service_commands::STOPPED));
        }
        let (signal, grace) = ending.unwrap_or(("TERM", GRACE));
        drop(self.call(["kill", id, signal]));
        let started = Instant::now();
        while started.elapsed() < grace && self.status(id).is_none_or(|s| s == "running") {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(self.call(["kill", id, "KILL"]));
        let deleted = self.call(["delete", "--force", id]).map(|_| ());
        network::disconnect(&self.bundle(id));
        if let Ok(parent) = &self.cgroups
            && self.oci.makes_no_cgroup()
        {
            crate::limits::remove(&format!("{parent}/{id}"));
        }
        deleted
    }
}

impl Runtime for RuncRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let id = &spec.id;
        let same = std::fs::read_to_string(self.record(id)).is_ok_and(|was| was == fingerprint(spec));
        let running = self.status(id).is_some_and(|s| s == "running") && network::joined(&self.bundle(id));
        if self.known().contains(id) && same && running {
            return Ok(());
        }
        services::may_start(self, spec).map_err(|reason| RuntimeError::Start { id: id.clone(), reason })?;
        // Whatever runs under this id now (stopped, or started another way) goes first.
        if self.status(id).is_some() {
            self.halt(id).map_err(|reason| RuntimeError::Start { id: id.clone(), reason })?;
        }
        self.make(spec).map_err(|reason| RuntimeError::Start { id: id.clone(), reason })?;
        self.known().insert(id.clone());
        Ok(())
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        if self.cgroups.is_err() || !self.known().contains(id) {
            return Ok(());
        }
        held_to::update(self, id, limits).map_err(|reason| RuntimeError::Limit { id: id.to_owned(), reason })
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.known().remove(id);
        if self.status(id).is_some() {
            self.halt(id).map_err(|reason| RuntimeError::Stop { id: id.to_owned(), reason })?;
        }
        self.forget(id);
        Ok(())
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        let known: Vec<String> = self.known().iter().cloned().collect();
        if known.is_empty() {
            return Ok(Vec::new());
        }
        let listed = self.list().map_err(|reason| RuntimeError::List { reason })?;
        let all = known
            .into_iter()
            .map(|id| {
                let status = match listed.get(&id).map(String::as_str) {
                    Some("running" | "created" | "paused") if network::joined(&self.bundle(&id)) => {
                        ProcessStatus::Running
                    }
                    Some("running" | "created" | "paused") => ProcessStatus::Exited {
                        code: None,
                        output_tail: format!("{}\n{}", output::tail(&self.log(&id)), network::ENDED)
                            .trim_start()
                            .to_owned(),
                    },
                    _ => ProcessStatus::Exited { code: None, output_tail: output::tail(&self.log(&id)) },
                };
                // For a test that fails under gVisor (decision 0107): what the listing said when this read as exited.
                #[cfg(test)]
                if matches!(status, ProcessStatus::Exited { .. }) {
                    eprintln!("{id} reads as exited: the listing said {:?}", listed.get(&id));
                }
                (id, status)
            })
            .collect();
        Ok(all)
    }

    fn output_tail(&self, id: &str) -> String {
        if self.known().contains(id) { output::tail(&self.log(id)) } else { String::new() }
    }

    /// From the container's cgroup; a runtime that holds no limits has none to read.
    fn usage(&self, id: &str) -> Option<Usage> {
        let parent = self.cgroups.as_ref().ok()?;
        if !self.known().contains(id) {
            return None;
        }
        usage::of(&format!("{parent}/{id}"))
    }

    /// From the container's cgroup, which stays until the container is deleted, whatever ended it.
    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        let parent = self.cgroups.as_ref().ok()?;
        if !self.known().contains(id) {
            return None;
        }
        usage::memory_stops(&format!("{parent}/{id}"))
    }

    /// Its limits as they are kept beside it, and its memory from its cgroup, which outlives what ran in it: one with no
    /// process left is held to nothing.
    fn held_to(&self, id: &str) -> Option<HeldTo> {
        let parent = self.cgroups.as_ref().ok()?;
        if self.pids(id)?.is_empty() {
            return None;
        }
        let used_mb = usage::without_file_cache(&format!("{parent}/{id}"))?;
        Some(HeldTo { limits: held_to::remembered(self, id)?, used_mb })
    }

    /// Every process in its cgroup; none known without cgroups of its own.
    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        let parent = self.cgroups.as_ref().ok()?;
        if !self.known().contains(id) {
            return None;
        }
        usage::pids(&format!("{parent}/{id}"))
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        if self.known().contains(id) { output::read(&self.log(id), from) } else { (String::new(), from) }
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        if self.known().contains(id) { output::size(&self.log(id)) } else { None }
    }

    fn hand_over(&self) {
        self.handed_over.store(true, Ordering::SeqCst);
    }

    fn listening(&self, id: &str) -> Option<bool> {
        crate::network::listening_in(self, id)
    }

    /// Every app has a network of its own, under runc or gVisor, whose port 80 pasta forwards to its caller port
    /// (decision 0167).
    fn takes_calls(&self) -> bool {
        true
    }

    fn runs_services(&self) -> Result<(), String> {
        services::run_here(self)
    }

    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Result<CommandOutcome, RuntimeError> {
        let ran = service_commands::run(self, id, words, limit);
        ran.map_err(|reason| RuntimeError::RunIn { id: id.to_owned(), reason })
    }

    fn snapshots(&self) -> Result<(), String> {
        self.snapshots.clone()
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        self.save(id, image).map_err(|reason| RuntimeError::Snapshot { id: id.to_owned(), reason })
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        self.bring_back(spec, image).map_err(|reason| RuntimeError::Restore { id: spec.id.clone(), reason })
    }

    /// What `save` kept for `bring_back` beside the image: the container's bundle, its records and its output. One
    /// that runs keeps them.
    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        if !self.known().contains(id) && self.status(id).is_none() {
            self.forget(id);
        }
        Ok(())
    }
}

impl Drop for RuncRuntime {
    fn drop(&mut self) {
        if self.handed_over.load(Ordering::SeqCst) {
            return;
        }
        let ids: Vec<String> = self.known().iter().cloned().collect();
        for id in ids {
            drop(Runtime::stop(self, &id));
        }
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "kept_tests.rs"]
mod kept;

#[cfg(test)]
#[path = "memory_stops_tests.rs"]
pub(crate) mod memory_stops;

#[cfg(test)]
#[path = "held_to_tests.rs"]
mod held_to_now;

#[cfg(test)]
#[path = "unlisted_tests.rs"]
mod unlisted;
