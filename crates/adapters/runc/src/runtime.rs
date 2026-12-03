//! The containers' lifecycle, by runc's command line. Each is made from a bundle (`<dir>/bundles/<id>`: its
//! `config.json` and an empty root), run detached with its output in `<dir>/<id>.log`, and known to runc under
//! `<dir>/state`. Containers outlive the agent, so an agent started after an upgrade or a crash takes over
//! those an earlier one recorded (`<dir>/<id>.fingerprint`: what each was started as), keeps any started the
//! same way again, and replaces the rest. Dropping the runtime stops them, unless it handed them over.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};

use crate::config::{self, Launch, NOBODY, fingerprint};
use crate::host::{Host, Layout};
use crate::log;
use crate::usage;

/// How long an app gets to stop after `TERM` before it is killed.
const GRACE: Duration = Duration::from_secs(5);
/// What a container gets of the agent's own environment: its locale, and how the server reaches the internet.
const PASSED: [&str; 10] = [
    "LANG",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];
/// Of those, the ones naming a certificate file the container is shown.
const CERTIFICATE_FILES: [&str; 2] = ["SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"];

#[derive(Debug)]
pub struct RuncRuntime {
    pub(crate) dir: PathBuf,
    host: Host,
    /// The cgroup each container's own is made in, when the runtime holds limits (the agent is root).
    cgroups: Option<String>,
    passed: Vec<(String, String)>,
    certificates: Vec<PathBuf>,
    /// The containers this runtime started or took over.
    known: Mutex<BTreeSet<String>>,
    /// Set by `hand_over`: dropping stops nothing.
    handed_over: AtomicBool,
    /// Whether CRIU can snapshot containers here, and why not (`snapshot::probe`).
    pub(crate) snapshots: Result<(), String>,
}

impl RuncRuntime {
    /// A runtime keeping its containers' bundles, output and records in `dir` (created if missing), their
    /// cgroups under `cgroups` (`/weft`) when the agent is root. Fails when runc cannot be run here.
    pub fn new(dir: impl Into<PathBuf>, cgroups: &str) -> std::io::Result<Self> {
        let dir = dir.into();
        let version = Command::new("runc").arg("--version").stdin(Stdio::null()).output();
        if !version.is_ok_and(|output| output.status.success()) {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "runc is not installed"));
        }
        if !cgroups.starts_with('/') || cgroups.contains("..") {
            return Err(std::io::Error::other(format!("`{cgroups}` is not a cgroup path")));
        }
        std::fs::create_dir_all(dir.join("state"))?;
        std::fs::create_dir_all(dir.join("bundles"))?;
        let host = Host::probe(&dir);
        let passed: Vec<(String, String)> =
            PASSED.iter().filter_map(|key| Some(((*key).to_owned(), std::env::var(key).ok()?))).collect();
        let certificates: BTreeSet<PathBuf> = passed
            .iter()
            .filter(|(key, _)| CERTIFICATE_FILES.contains(&key.as_str()))
            .map(|(_, value)| PathBuf::from(value))
            .filter(|path| path.is_absolute() && path.is_file())
            .collect();
        let certificates = certificates.into_iter().collect();
        let runtime = Self {
            snapshots: crate::snapshot::probe(host.root),
            cgroups: host.root.then(|| cgroups.trim_end_matches('/').to_owned()),
            host,
            passed,
            certificates,
            known: Mutex::default(),
            handed_over: AtomicBool::new(false),
            dir,
        };
        runtime.take_over();
        Ok(runtime)
    }

    /// Whether containers are held to their limits: only an agent running as root can.
    pub fn holds_limits(&self) -> bool {
        self.cgroups.is_some()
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
        let mut command = Command::new("runc");
        command.arg("--root").arg(self.dir.join("state")).stdin(Stdio::null());
        command
    }

    /// Runs runc, answering what it printed, or what it said went wrong.
    pub(crate) fn call<const N: usize>(&self, args: [&str; N]) -> Result<String, String> {
        let output = self.runc().args(args).output().map_err(|e| format!("cannot run runc: {e}"))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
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
        let json = self.call(["list", "--format", "json"])?;
        let all: Option<Vec<serde_json::Value>> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        let status = |c: &serde_json::Value| -> Option<(String, String)> {
            Some((c.get("id")?.as_str()?.to_owned(), c.get("status")?.as_str()?.to_owned()))
        };
        Ok(all.unwrap_or_default().iter().filter_map(status).collect())
    }

    pub(crate) fn status(&self, id: &str) -> Option<String> {
        let json = self.call(["state", id]).ok()?;
        let state: serde_json::Value = serde_json::from_str(&json).ok()?;
        Some(state.get("status")?.as_str()?.to_owned())
    }

    /// Takes over what an earlier runtime here recorded; a container it did not record is removed.
    fn take_over(&self) {
        for id in self.list().unwrap_or_default().into_keys() {
            if self.record(&id).exists() {
                self.known().insert(id);
            } else {
                drop(self.halt(&id));
            }
        }
    }

    /// Makes the container and starts it, detached.
    fn make(&self, spec: &ProcessSpec) -> Result<(), String> {
        let bundle = self.bundle(&spec.id);
        let rootfs = bundle.join("rootfs");
        let made = std::fs::remove_dir_all(&bundle)
            .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            .and_then(|()| std::fs::create_dir_all(&rootfs))
            // The container's `/`: one anyone may pass through, whatever the agent's umask made it.
            .and_then(|()| std::fs::set_permissions(&rootfs, std::fs::Permissions::from_mode(0o755)))
            .and_then(|()| self.links(&rootfs))
            .and_then(|()| File::create(self.log(&spec.id)).map(drop))
            .and_then(|()| self.write_config(spec))
            // runc gives the container's user its output file (it hands a process its own stdio), which is what
            // lets the wrapper open it again inside, at `OUTPUT`.
            .and_then(|()| File::options().append(true).open(self.log(&spec.id)));
        let log = made.map_err(|e| format!("cannot prepare its container: {e}"))?;
        let errors = log.try_clone().map_err(|e| e.to_string())?;
        // Under a umask of 022, whatever the agent's: the folders runc makes for mount points (`/etc`, the
        // build's parents) must be ones the app's user can pass through.
        let ran = Command::new("sh")
            .args(["-c", "umask 022 && exec runc \"$@\"", "runc", "--root"])
            .arg(self.dir.join("state"))
            .args(["run", "--detach", "--bundle"])
            .arg(&bundle)
            .arg(&spec.id)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors)
            .status()
            .map_err(|e| format!("cannot run runc: {e}"))?;
        if !ran.success() {
            drop(self.call(["delete", "--force", &spec.id]));
            let said = log::tail(&self.log(&spec.id));
            return Err(if said.is_empty() { format!("runc exited with {ran}") } else { said });
        }
        std::fs::write(self.record(&spec.id), fingerprint(spec)).map_err(|e| e.to_string())
    }

    /// Writes the container's `config.json` into its bundle, as `spec` says it runs now.
    pub(crate) fn write_config(&self, spec: &ProcessSpec) -> std::io::Result<()> {
        let bundle = self.bundle(&spec.id);
        let user = if self.host.root { owner(&spec.build) } else { (0, 0) };
        let launch = Launch {
            spec,
            host: &self.host,
            cgroup: self.cgroups.as_ref().map(|parent| format!("{parent}/{}", spec.id)),
            user,
            passed: &self.passed,
            certificates: &self.certificates,
            output: &self.log(&spec.id),
            criu: &bundle.join(crate::snapshot::OPTIONS),
        };
        let json = serde_json::to_vec_pretty(&config::config(&launch, &bundle.join("rootfs")))?;
        std::fs::write(bundle.join("config.json"), json)
    }

    /// The links of a merged-`/usr` system (`/bin` to `usr/bin`), made the same in the container's root.
    fn links(&self, rootfs: &Path) -> std::io::Result<()> {
        for layout in &self.host.layout {
            if let Layout::Link { name, target } = layout {
                let name = name.strip_prefix("/").unwrap_or(name);
                std::os::unix::fs::symlink(target, rootfs.join(name))?;
            }
        }
        Ok(())
    }

    /// `TERM`, `KILL` after the grace period, then the container is deleted with its cgroup.
    fn halt(&self, id: &str) -> Result<(), String> {
        drop(self.call(["kill", id, "TERM"]));
        let started = Instant::now();
        while started.elapsed() < GRACE && self.status(id).is_some_and(|s| s == "running") {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(self.call(["kill", id, "KILL"]));
        self.call(["delete", "--force", id]).map(|_| ())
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
        if self.cgroups.is_none() || !self.known().contains(id) {
            return Ok(());
        }
        let mut command = self.runc();
        command.arg("update").args(config::update_flags(limits, self.host.swap)).arg(id);
        let output =
            command.output().map_err(|e| RuntimeError::Limit { id: id.to_owned(), reason: e.to_string() })?;
        if output.status.success() {
            return Ok(());
        }
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(RuntimeError::Limit { id: id.to_owned(), reason })
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.known().remove(id);
        if self.status(id).is_some() {
            self.halt(id).map_err(|reason| RuntimeError::Stop { id: id.to_owned(), reason })?;
        }
        drop(std::fs::remove_dir_all(self.bundle(id)));
        drop(std::fs::remove_file(self.record(id)));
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

    /// From the container's cgroup; a runtime that holds no limits (the agent is not root) has none to read.
    fn usage(&self, id: &str) -> Option<Usage> {
        let parent = self.cgroups.as_ref()?;
        if !self.known().contains(id) {
            return None;
        }
        usage::of(&format!("{parent}/{id}"))
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        if self.known().contains(id) { log::read(&self.log(id), from) } else { (String::new(), from) }
    }

    fn hand_over(&self) {
        self.handed_over.store(true, Ordering::SeqCst);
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

/// Who owns a build: its app runs as them, and never as root.
fn owner(build: &Path) -> (u32, u32) {
    match std::fs::metadata(build) {
        Ok(meta) if meta.uid() != 0 => (meta.uid(), meta.gid()),
        _ => NOBODY,
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
pub(crate) mod tests;
