//! A `Runtime` over plain processes, for laptops and tests: each process is `sh -c <command>` in its own
//! process group, with a clean environment and its output in `<dir>/<id>.log`. Containers (containerd)
//! are the production runtime; this one isolates nothing and limits nothing.
//!
//! Its processes do not outlive it: dropping the runtime stops them, and a runtime started after an agent
//! that died without stopping them stops the leftovers it recorded (`<dir>/<id>.pid`), once it has checked
//! through `/proc` that the process group is still the one it started.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError};

use crate::TAIL_BYTES;

/// Set in every process's environment, so a leftover can be told apart from a stranger with the same pid.
const MARK: &str = "WEFT_PROCESS";
/// How long a process gets to stop after `TERM` before it is killed.
const GRACE: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct ProcessRuntime {
    dir: PathBuf,
    processes: Mutex<BTreeMap<String, Child>>,
}

impl ProcessRuntime {
    /// A runtime keeping its logs and records in `dir` (created if missing). Leftovers of a previous runtime
    /// there are stopped first.
    pub fn new(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        stop_leftovers(&dir)?;
        Ok(Self { dir, processes: Mutex::default() })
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

    fn spawn(&self, spec: &ProcessSpec) -> std::io::Result<Child> {
        let log = File::create(self.log(&spec.id))?;
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!("exec 2>&1\n{}", spec.command))
            .current_dir(&spec.dir)
            // A clean environment: the agent's own (its token among it) is not the app's business.
            .env_clear()
            .envs(["PATH", "HOME", "LANG"].iter().filter_map(|k| Some((k, std::env::var_os(k)?))))
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .env(MARK, &spec.id)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(Stdio::null());
        #[cfg(unix)]
        command.process_group(0);
        let child = command.spawn()?;
        std::fs::write(self.record(&spec.id), child.id().to_string())?;
        Ok(child)
    }
}

impl Runtime for ProcessRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let mut processes = self.table();
        if let Some(child) = processes.get_mut(&spec.id)
            && matches!(child.try_wait(), Ok(None))
        {
            return Ok(());
        }
        let child = self
            .spawn(spec)
            .map_err(|e| RuntimeError::Start { id: spec.id.clone(), reason: e.to_string() })?;
        processes.insert(spec.id.clone(), child);
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        let Some(mut child) = self.table().remove(id) else { return Ok(()) };
        terminate(&mut child).map_err(|e| RuntimeError::Stop { id: id.to_owned(), reason: e.to_string() })?;
        let _ = std::fs::remove_file(self.record(id));
        Ok(())
    }

    fn processes(&self) -> Vec<(String, ProcessStatus)> {
        self.table()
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
            .collect()
    }

    fn output_tail(&self, id: &str) -> String {
        if self.known(id) { tail(&self.log(id)) } else { String::new() }
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        if !self.known(id) {
            return (String::new(), from);
        }
        let Ok(mut file) = File::open(self.log(id)) else { return (String::new(), from) };
        let end = file.metadata().map_or(0, |m| m.len());
        let start = if from > end { 0 } else { from };
        // At most a megabyte a read, cut at the last whole line, so a flood is read over several turns.
        let mut bytes = Vec::new();
        let read =
            file.seek(SeekFrom::Start(start)).and_then(|_| (&mut file).take(1 << 20).read_to_end(&mut bytes));
        if read.is_err() {
            return (String::new(), start);
        }
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |last| last + 1);
        let whole = if whole == 0 && bytes.len() == 1 << 20 { bytes.len() } else { whole };
        bytes.truncate(whole);
        (String::from_utf8_lossy(&bytes).into_owned(), start + bytes.len() as u64)
    }
}

impl ProcessRuntime {
    fn known(&self, id: &str) -> bool {
        self.table().contains_key(id)
    }
}

impl Drop for ProcessRuntime {
    fn drop(&mut self) {
        let ids: Vec<String> = self.table().keys().cloned().collect();
        for id in ids {
            let _ = Runtime::stop(self, &id);
        }
    }
}

/// `TERM` to the whole group, `KILL` after the grace period, then reaps the shell.
fn terminate(child: &mut Child) -> std::io::Result<()> {
    signal_group(child.id(), "TERM");
    let started = Instant::now();
    while child.try_wait()?.is_none() && started.elapsed() < GRACE {
        std::thread::sleep(Duration::from_millis(20));
    }
    // The shell may be gone while something it started is not: the group gets `KILL` either way.
    signal_group(child.id(), "KILL");
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    child.wait()?;
    Ok(())
}

/// Signals a process group with `kill`, which needs no `unsafe` code. A group that is already gone is fine.
fn signal_group(group: u32, signal: &str) {
    let _ = Command::new("kill")
        .args([&format!("-{signal}"), "--", &format!("-{group}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Stops the groups a previous runtime in `dir` recorded and did not stop, if they are still its own.
fn stop_leftovers(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".pid")) else {
            continue;
        };
        if let Ok(group) = std::fs::read_to_string(&path).map(|text| text.trim().to_owned())
            && let Ok(group) = group.parse::<u32>()
            && ours(group, id)
        {
            signal_group(group, "KILL");
        }
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

/// Whether process `pid` carries this runtime's mark for `id` (Linux; elsewhere nothing is ever ours).
fn ours(pid: u32, id: &str) -> bool {
    let wanted = format!("{MARK}={id}");
    std::fs::read(format!("/proc/{pid}/environ"))
        .is_ok_and(|environ| environ.split(|b| *b == 0).any(|entry| entry == wanted.as_bytes()))
}

/// The end of a log, for a person to read.
fn tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else { return String::new() };
    let length = file.metadata().map_or(0, |m| m.len());
    let start = length.saturating_sub(u64::try_from(TAIL_BYTES).unwrap_or(u64::MAX));
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).and_then(|_| file.read_to_end(&mut bytes)).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
