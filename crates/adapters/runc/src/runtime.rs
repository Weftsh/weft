//! The containers' lifecycle, by runc's command line. Each is made from a bundle (`<dir>/bundles/<id>`: its
//! `config.json` and an empty root), run detached with its output in `<dir>/<id>.log`, and known to runc under
//! `<dir>/state`. Containers outlive the agent, so an agent started after an upgrade or a crash takes over
//! those an earlier one recorded (`<dir>/<id>.fingerprint`: what each was started as), keeps any started the
//! same way again, and replaces the rest. Dropping the runtime stops them, unless it handed them over.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};

use crate::cli;
use crate::config::fingerprint;
use crate::delegation;
use crate::held_to;
use crate::host::{self, Host};
use crate::log;
use crate::network;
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
    pub(crate) sources: Mutex<BTreeMap<String, crate::sources::Sources>>,
    /// Set by `hand_over`: dropping stops nothing.
    handed_over: AtomicBool,
    /// Whether CRIU can snapshot containers here, and why not (`snapshot::probe`).
    pub(crate) snapshots: Result<(), String>,
}

impl RuncRuntime {
    /// A runtime keeping its containers' bundles, output and records in `dir` (created if missing), their
    /// cgroups under `cgroups` (`/weft`) when the agent is root, and in the cgroup systemd handed it otherwise.
    /// Fails when runc cannot be run here.
    pub fn new(dir: impl Into<PathBuf>, cgroups: &str) -> std::io::Result<Self> {
        let dir = dir.into();
        cli::usable(cgroups)?;
        std::fs::create_dir_all(dir.join("state"))?;
        std::fs::create_dir_all(dir.join("bundles"))?;
        let host = Host::probe(&dir);
        let (passed, certificates) = host::passed();
        let runtime = Self {
            snapshots: crate::snapshot::probe(host.root),
            cgroups: delegation::parent(&host, cgroups.trim_end_matches('/'), ""),
            host,
            passed,
            certificates,
            known: Mutex::default(),
            sources: Mutex::default(),
            handed_over: AtomicBool::new(false),
            dir,
        };
        runtime.take_over();
        Ok(runtime)
    }

    /// Whether containers are held to their limits, and why not: an agent that is neither root nor handed a
    /// cgroup of its own cannot.
    pub fn limits(&self) -> Result<(), String> {
        self.cgroups.as_ref().map(drop).map_err(Clone::clone)
    }

    /// Makes one container that says a word and ends, and removes it: whether runc can make containers on this
    /// server at all, which an installed runc does not promise (a kernel or security policy that refuses user
    /// namespaces refuses rootless ones). Answers why not when it cannot.
    pub fn check(&self) -> Result<(), String> {
        const ID: &str = "weft-check";
        let build = self.dir.join("check");
        std::fs::create_dir_all(&build)
            .and_then(|()| std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o755)))
            .map_err(|e| format!("cannot make its folder: {e}"))?;
        let spec = ProcessSpec {
            id: ID.to_owned(),
            command: "echo weft-check".to_owned(),
            build: build.clone(),
            dir: build,
            env: Vec::new(),
            limits: AppLimits::for_environment(weft_domain::EnvTarget::Preview),
            image: None,
            toolchain: Vec::new(),
            calls: None,
        };
        let ran = self.start(&spec).map_err(|e| e.to_string()).and_then(|()| {
            let started = Instant::now();
            while self.status(ID).is_some_and(|s| s == "running") && started.elapsed() < GRACE {
                std::thread::sleep(Duration::from_millis(10));
            }
            let said = log::tail(&self.log(ID));
            if said.trim() == "weft-check" { Ok(()) } else { Err(format!("a test container said {said:?}")) }
        });
        drop(self.stop(ID));
        drop(std::fs::remove_file(self.log(ID)));
        ran
    }

    pub(crate) fn known(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn runc(&self) -> Command {
        cli::runc(&self.dir.join("state"))
    }

    /// Runs runc, answering what it printed, or what it said went wrong.
    pub(crate) fn call<const N: usize>(&self, args: [&str; N]) -> Result<String, String> {
        cli::call(&self.dir.join("state"), &args)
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
        cli::list(&self.dir.join("state"))
    }

    pub(crate) fn status(&self, id: &str) -> Option<String> {
        let json = self.call(["state", id]).ok()?;
        let state: serde_json::Value = serde_json::from_str(&json).ok()?;
        Some(state.get("status")?.as_str()?.to_owned())
    }

    /// Takes over what an earlier runtime here recorded; a container it did not record is removed.
    fn take_over(&self) {
        for id in self.list().unwrap_or_default().into_keys() {
            if self.record(&id).exists() && delegation::held(self, &id) {
                if let Err(why) = held_to::restore(self, &id) {
                    eprintln!("{id} runs on, but could not be held to its limits again: {why}");
                }
                self.known().insert(id);
            } else {
                drop(self.halt(&id));
            }
        }
    }

    /// `TERM`, `KILL` after the grace period, then the container is deleted with its cgroup.
    fn halt(&self, id: &str) -> Result<(), String> {
        drop(self.call(["kill", id, "TERM"]));
        let started = Instant::now();
        while started.elapsed() < GRACE && self.status(id).is_some_and(|s| s == "running") {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(self.call(["kill", id, "KILL"]));
        let deleted = self.call(["delete", "--force", id]).map(|_| ());
        network::disconnect(&self.bundle(id));
        deleted
    }
}

impl Runtime for RuncRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let id = &spec.id;
        let same = std::fs::read_to_string(self.record(id)).is_ok_and(|was| was == fingerprint(spec));
        if self.known().contains(id) && same && self.status(id).is_some_and(|s| s == "running") {
            return Ok(());
        }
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
        drop(std::fs::remove_dir_all(self.bundle(id)));
        drop(std::fs::remove_file(self.record(id)));
        held_to::forget(self, id);
        Ok(())
    }

    fn processes(&self) -> Vec<(String, ProcessStatus)> {
        let known: Vec<String> = self.known().iter().cloned().collect();
        let listed = self.list();
        known
            .into_iter()
            .map(|id| {
                let status = match listed.as_ref().map(|all| all.get(&id).map(String::as_str)) {
                    Ok(Some("running" | "created" | "paused")) => ProcessStatus::Running,
                    Ok(_) => ProcessStatus::Exited { code: None, output_tail: log::tail(&self.log(&id)) },
                    Err(reason) => ProcessStatus::Exited { code: None, output_tail: reason.clone() },
                };
                (id, status)
            })
            .collect()
    }

    fn output_tail(&self, id: &str) -> String {
        if self.known().contains(id) { log::tail(&self.log(id)) } else { String::new() }
    }

    /// From the container's cgroup; a runtime that holds no limits has none to read.
    fn usage(&self, id: &str) -> Option<Usage> {
        let parent = self.cgroups.as_ref().ok()?;
        if !self.known().contains(id) {
            return None;
        }
        usage::of(&format!("{parent}/{id}"))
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
        if self.known().contains(id) { log::read(&self.log(id), from) } else { (String::new(), from) }
    }

    fn hand_over(&self) {
        self.handed_over.store(true, Ordering::SeqCst);
    }

    fn listening(&self, id: &str) -> Option<bool> {
        crate::network::listening_in(self, id)
    }

    /// Every app has a network of its own, whose port 80 pasta forwards to its caller port (decision 0167).
    fn takes_calls(&self) -> bool {
        true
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
