//! A `Runtime` over plain processes, for laptops and tests: each process is `sh -c <command>` in its own
//! process group, with a clean environment and its output in `<dir>/<id>.log`. Containers
//! (`weft-adapter-runc`) are the production runtime; this one isolates nothing and limits nothing.
//!
//! Dropping the runtime stops its processes, unless it handed them over first (`hand_over`, as an agent stopping
//! for an upgrade does): then they keep serving, and the next runtime in the same `dir` takes them over from
//! what it recorded (`<dir>/<id>.pid`: the process group and a fingerprint of what it was started as), once it
//! has checked through `/proc` that each group is still its own. So does a runtime started after an agent that
//! died. A process taken over is kept when it is started again the same way, and replaced when not. What a process
//! printed goes when it is stopped, and what one left that no runtime takes over goes then.

use std::collections::BTreeMap;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_domain::AppLimits;
use weft_os::output::{self, tail};
use weft_os::{Signal, signal_group};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};

/// Why it runs no service of a team's, for whoever runs the server: a database's image is never run on the server
/// itself, as an app's is not (decision 0207).
const NO_SERVICES: &str = "a service, such as a database, runs only in containers, and this server runs plain processes. \
                           Have the agent run containers (`journalctl -u weft-agent` says why it does not, or its \
                           WEFT_RUNTIME is `processes`), or use another server";

/// Set in every process's environment, so a leftover can be told apart from a stranger with the same pid.
const MARK: &str = "WEFT_PROCESS";
/// Set beside it: the runtime's folder. Two agents on one machine may run the same id (a spread on the test stack), and
/// each counts only its own.
const FOLDER: &str = "WEFT_PROCESS_DIR";
/// How long a process gets to stop after `TERM` before it is killed.
const GRACE: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct ProcessRuntime {
    /// Absolute and without links, so it is the same folder to the next runtime however that one was given it.
    dir: PathBuf,
    processes: Mutex<BTreeMap<String, Child>>,
    /// Processes a runtime before this one left running, by id.
    taken_over: Mutex<BTreeMap<String, TakenOver>>,
    /// Set by `hand_over`: dropping stops nothing.
    handed_over: AtomicBool,
}

/// A process an earlier runtime started: its process group, and what it was started as.
#[derive(Debug, Clone)]
struct TakenOver {
    group: u32,
    fingerprint: String,
}

impl ProcessRuntime {
    /// A runtime keeping its logs and records in `dir` (created if missing). Leftovers of a previous runtime
    /// there are stopped first.
    pub fn new(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        let dir = dir.canonicalize()?;
        let taken_over = Mutex::new(take_over(&dir)?);
        Ok(Self { dir, processes: Mutex::default(), taken_over, handed_over: AtomicBool::new(false) })
    }

    fn taken(&self) -> MutexGuard<'_, BTreeMap<String, TakenOver>> {
        self.taken_over.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn table(&self) -> MutexGuard<'_, BTreeMap<String, Child>> {
        self.processes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn log(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.log"))
    }

    fn record(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.pid"))
    }

    /// Removes what is kept of a process that was stopped.
    fn forget(&self, id: &str) {
        for file in [self.record(id), self.log(id)] {
            let _ = std::fs::remove_file(file);
        }
    }

    fn spawn(&self, spec: &ProcessSpec) -> std::io::Result<Child> {
        let log = File::create(self.log(&spec.id))?;
        let mut command = Command::new("sh");
        // nosemgrep: shell-script-built-from-values -- an app's command is the project's own shell line
        command
            .arg("-c")
            .arg(format!("exec 2>&1\n{}", spec.command))
            .current_dir(&spec.dir)
            // A clean environment: the agent's own (its token among it) is not the app's business.
            .env_clear()
            .envs(crate::passed_through())
            .envs(crate::path_with(&[], &spec.toolchain).map(|path| ("PATH", path)))
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .env(MARK, &spec.id)
            .env(FOLDER, &self.dir)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(Stdio::null());
        #[cfg(unix)]
        command.process_group(0);
        let child = command.spawn()?;
        std::fs::write(self.record(&spec.id), format!("{}\n{}\n", child.id(), fingerprint(spec)))?;
        Ok(child)
    }
}

impl Runtime for ProcessRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        // An OCI/Dockerfile image must run inside a container runtime: its ENTRYPOINT (e.g. docker-entrypoint.sh)
        // is not a host shell command. Silently running it as `sh -c` caused the v0.1.8 outage (decision 0207).
        if spec.image.is_some() {
            return Err(RuntimeError::Start {
                id: spec.id.clone(),
                reason: "this app is built from a Dockerfile image: ProcessRuntime cannot run it as a host \
                         process (its ENTRYPOINT would be `sh -c` on the server). Use containers \
                         (weft-runtime / runc); refusing so docker-entrypoint.sh is never sought on the host \
                         (decision 0207)"
                    .to_owned(),
            });
        }
        if spec.service.is_some() {
            return Err(RuntimeError::Start { id: spec.id.clone(), reason: NO_SERVICES.to_owned() });
        }
        let mut processes = self.table();
        if let Some(child) = processes.get_mut(&spec.id)
            && matches!(child.try_wait(), Ok(None))
        {
            return Ok(());
        }
        // One taken over is kept when it was started the same way and still runs; otherwise it is replaced.
        // Out of the lock first: the guard of an `if let`'s scrutinee lives through its block.
        let earlier = self.taken().remove(&spec.id);
        if let Some(earlier) = earlier {
            if earlier.fingerprint == fingerprint(spec) && ours(earlier.group, &spec.id) {
                self.taken().insert(spec.id.clone(), earlier);
                return Ok(());
            }
            stop_group(earlier.group, &spec.id);
        }
        let child = self
            .spawn(spec)
            .map_err(|e| RuntimeError::Start { id: spec.id.clone(), reason: e.to_string() })?;
        processes.insert(spec.id.clone(), child);
        Ok(())
    }

    /// Plain processes are held to nothing.
    fn limit(&self, _id: &str, _limits: AppLimits) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        let earlier = self.taken().remove(id);
        if let Some(earlier) = earlier {
            stop_group(earlier.group, id);
            self.forget(id);
        }
        let Some(mut child) = self.table().remove(id) else { return Ok(()) };
        terminate(&mut child).map_err(|e| RuntimeError::Stop { id: id.to_owned(), reason: e.to_string() })?;
        self.forget(id);
        Ok(())
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        let mut all: Vec<(String, ProcessStatus)> = self
            .table()
            .iter_mut()
            .map(|(id, child)| {
                let status = match child.try_wait() {
                    Ok(None) => ProcessStatus::Running,
                    Ok(Some(status)) => {
                        ProcessStatus::Exited { code: status.code(), output_tail: tail(&self.log(id)) }
                    }
                    Err(error) => ProcessStatus::Exited { code: None, output_tail: error.to_string() },
                };
                (id.clone(), status)
            })
            .collect();
        // One taken over is not this runtime's child: how it ended is unknown, only that it did.
        let taken = self.taken().clone();
        for (id, earlier) in &taken {
            let status = if ours(earlier.group, id) {
                ProcessStatus::Running
            } else {
                ProcessStatus::Exited { code: None, output_tail: tail(&self.log(id)) }
            };
            all.push((id.clone(), status));
        }
        all.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(all)
    }

    fn output_tail(&self, id: &str) -> String {
        if self.known(id) { tail(&self.log(id)) } else { String::new() }
    }

    /// Every process carrying its mark, found in `/proc`, but those of a runtime in another folder: a scan of every
    /// process on the machine, which is fine for laptops and tests; containers read their cgroup instead.
    fn usage(&self, id: &str) -> Option<Usage> {
        if !self.known(id) {
            return None;
        }
        let pids = std::fs::read_dir("/proc").ok()?.flatten();
        let pids = pids.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
        crate::usage::of(pids.filter(|pid| ours(*pid, id) && !of_another(*pid, &self.dir)))
    }

    /// Every process in its group: the shell's pid is the group's, for those this runtime started and those it took
    /// over alike.
    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        let started = self.table().get(id).map(Child::id);
        let group = started.or_else(|| self.taken().get(id).map(|earlier| earlier.group))?;
        crate::group::members(group)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        if !self.known(id) {
            return (String::new(), from);
        }
        output::read(&self.log(id), from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        if self.known(id) { output::size(&self.log(id)) } else { None }
    }

    fn hand_over(&self) {
        self.handed_over.store(true, Ordering::SeqCst);
    }

    fn runs_services(&self) -> Result<(), String> {
        Err(NO_SERVICES.to_owned())
    }
}

impl ProcessRuntime {
    fn known(&self, id: &str) -> bool {
        self.table().contains_key(id) || self.taken().contains_key(id)
    }
}

impl Drop for ProcessRuntime {
    fn drop(&mut self) {
        if self.handed_over.load(Ordering::SeqCst) {
            return;
        }
        let mut ids: Vec<String> = self.table().keys().cloned().collect();
        ids.extend(self.taken().keys().cloned());
        for id in ids {
            let _ = Runtime::stop(self, &id);
        }
    }
}

/// `TERM` to the whole group, `KILL` after the grace period, then reaps the shell.
fn terminate(child: &mut Child) -> std::io::Result<()> {
    signal_group(child.id(), Signal::TERM);
    weft_os::wait_within(child, GRACE)?;
    // The shell may be gone while something it started is not: the group gets `KILL` either way.
    signal_group(child.id(), Signal::KILL);
    Ok(())
}

/// What an earlier runtime in `dir` recorded and left running, if each group is still its own; a record with
/// no fingerprint (an older runtime's) is stopped, as are records whose group is gone or is a stranger's. The output
/// of whatever is not taken over is removed: nothing reads it any more. Every record is read before any is acted on, and
/// one that is there and cannot be read is an error (decision 2406): its process may run, and nobody else knows of it.
fn take_over(dir: &Path) -> std::io::Result<BTreeMap<String, TakenOver>> {
    let mut records = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "pid") {
            records.push((read_record(&path)?, path));
        }
    }
    let mut taken = BTreeMap::new();
    for (text, path) in records {
        let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else { continue };
        let mut lines = text.lines();
        let group = lines.next().and_then(|line| line.trim().parse::<u32>().ok());
        let fingerprint = lines.next().map(str::trim).filter(|f| !f.is_empty());
        match (group, fingerprint) {
            (Some(group), Some(fingerprint)) if ours(group, id) => {
                taken.insert(id.to_owned(), TakenOver { group, fingerprint: fingerprint.to_owned() });
                continue;
            }
            (Some(group), None) if ours(group, id) => signal_group(group, Signal::KILL),
            _ => {}
        }
        std::fs::remove_file(&path)?;
    }
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let of = name.to_str().and_then(|name| name.strip_suffix(".log"));
        if of.is_some_and(|id| !taken.contains_key(id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(taken)
}

/// What the record at `path` says: nothing where it is no text, or a link to nothing.
fn read_record(path: &Path) -> std::io::Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8(bytes).unwrap_or_default()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => {
            let said = format!(
                "cannot read {}, the record of a process that may still run: {error}. Mend the file, or stop its \
                 process and remove it",
                path.display()
            );
            Err(std::io::Error::new(error.kind(), said))
        }
    }
}

/// `TERM` to a group this runtime did not start, then `KILL` after the grace period.
fn stop_group(group: u32, id: &str) {
    signal_group(group, Signal::TERM);
    let started = Instant::now();
    while ours(group, id) && started.elapsed() < GRACE {
        std::thread::sleep(Duration::from_millis(20));
    }
    signal_group(group, Signal::KILL);
}

/// What a process was started as (its command, folder and environment), as a hash that stays the same across
/// builds of the agent, so an upgraded one recognises what the last one started: FNV-1a, 64 bits.
fn fingerprint(spec: &ProcessSpec) -> String {
    let mut env = spec.env.clone();
    env.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let parts = [spec.command.clone(), spec.dir.to_string_lossy().into_owned()]
        .into_iter()
        .chain(env.into_iter().map(|(k, v)| format!("{k}={v}")));
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Whether process `pid` carries a runtime's mark for `id` (Linux; elsewhere nothing is ever ours).
fn ours(pid: u32, id: &str) -> bool {
    carried(pid, MARK).is_some_and(|found| found == id.as_bytes())
}

/// Whether process `pid` says that a runtime in another folder than `dir` started it. One that names no folder was
/// started by an agent from before they were named, and may be ours.
fn of_another(pid: u32, dir: &Path) -> bool {
    carried(pid, FOLDER).is_some_and(|found| found != dir.as_os_str().as_encoded_bytes())
}

/// What process `pid` was started with as its environment's `name`.
fn carried(pid: u32, name: &str) -> Option<Vec<u8>> {
    let environ = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let mut entries = environ.split(|b| *b == 0);
    entries.find_map(|entry| Some(entry.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?.to_vec()))
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
