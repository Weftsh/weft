//! A runtime that runs nothing: it remembers what it was asked to start, and tests make processes exit. It
//! keeps snapshots in memory, so they go with it, as a server's would with its disk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use weft_domain::AppLimits;
use weft_ports::{HeldTo, MemoryStops, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};

use crate::lock;
use crate::runtime_services::{Ended, Services};

#[derive(Debug, Default)]
pub struct MemoryRuntime {
    processes: Mutex<BTreeMap<String, (ProcessSpec, ProcessStatus)>>,
    output: Mutex<BTreeMap<String, String>>,
    /// Each snapshot by its image folder: the process as it was started.
    snapshots: Mutex<BTreeMap<PathBuf, ProcessSpec>>,
    /// Why it cannot snapshot, when a test says it cannot.
    unable: Mutex<Option<String>>,
    /// Why the next checkpoints fail, when a test says they do.
    failing: Mutex<Option<String>>,
    /// Why the next restores fail, when a test says they do.
    refusing: Mutex<Option<String>>,
    /// Why it cannot tell what runs, when a test says it cannot.
    unlisted: Mutex<Option<String>>,
    /// The processes restored from a snapshot, in order.
    restored: Mutex<Vec<String>>,
    /// What tests say each process has used.
    usage: Mutex<BTreeMap<String, Usage>>,
    /// The memory tests say each process uses without its file cache, in MB.
    used_mb: Mutex<BTreeMap<String, u64>>,
    /// Why it cannot change what a process is held to, when a test says it cannot.
    unlimited: Mutex<Option<String>>,
    /// Whether it cannot tell what a process is held to, when a test says so.
    untold: Mutex<bool>,
    /// How often tests said something of each process was stopped for memory, and its own limit reached.
    memory: Mutex<BTreeMap<String, (u64, u64)>>,
    /// The pids tests say each process runs as.
    pids: Mutex<BTreeMap<String, Vec<u32>>>,
    /// Listeners tests have let go of the next time the runtime is asked for a process's pids.
    let_go: Mutex<Vec<std::net::TcpListener>>,
    /// Whether it takes apps' calls to each other, as a runtime with networks of their own does.
    calls: Mutex<bool>,
    /// Exit code and output for a process that must die as soon as `start` records it (decision 0206).
    die_on_start: Mutex<Option<(i32, String)>>,
    /// The processes that do not listen, where a test says that every other one does; until then it cannot tell.
    deaf: Mutex<Option<BTreeSet<String>>>,
    /// Held by a test while no checkpoint may finish.
    checkpointing: Mutex<()>,
    /// What a test does each time a process was started.
    as_started: OnceLock<AsStarted>,
    pub(crate) services: Services,
}

struct AsStarted(Box<dyn Fn(&str) + Send + Sync>);

impl std::fmt::Debug for AsStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AsStarted")
    }
}

impl MemoryRuntime {
    /// Makes a process stop by itself, as a crash would.
    pub fn exit(&self, id: &str, code: Option<i32>, output_tail: &str) {
        if let Some((_, status)) = lock(&self.processes).get_mut(id) {
            *status = ProcessStatus::Exited { code, output_tail: output_tail.to_owned() };
            lock(&self.output).insert(id.to_owned(), output_tail.to_owned());
        }
    }

    /// The next `start` leaves the process exited, as a worker that crashes during startup.
    pub fn die_on_start(&self, code: i32, output_tail: &str) {
        *lock(&self.die_on_start) = Some((code, output_tail.to_owned()));
    }

    /// Makes it a runtime that says whether a process listens (`Runtime::listening`): each does but those in `ids`.
    pub fn all_listen_but(&self, ids: &[&str]) {
        *lock(&self.deaf) = Some(ids.iter().map(|id| (*id).to_owned()).collect());
    }

    /// Lets no checkpoint finish until what it returns is dropped, as one of a large app takes its time.
    pub fn hold_checkpoints(&self) -> MutexGuard<'_, ()> {
        lock(&self.checkpointing)
    }

    /// Does `this` with a process's id each time one was started, before whoever started it goes on. The first one stays.
    pub fn as_started(&self, this: impl Fn(&str) + Send + Sync + 'static) {
        self.as_started.get_or_init(|| AsStarted(Box::new(this)));
    }

    /// Makes a running process print something.
    pub fn print(&self, id: &str, text: &str) {
        lock(&self.output).entry(id.to_owned()).or_default().push_str(text);
    }

    /// Makes a process have used `usage` so far, until it stops.
    pub fn set_usage(&self, id: &str, usage: Usage) {
        lock(&self.usage).insert(id.to_owned(), usage);
    }

    /// Makes a process use `used_mb` of memory without its file cache, until it stops: none until then.
    pub fn set_used_mb(&self, id: &str, used_mb: u64) {
        lock(&self.used_mb).insert(id.to_owned(), used_mb);
    }

    /// Makes every change of limits fail, for `why`, until a test says `None`.
    pub fn refuse_limits(&self, why: Option<&str>) {
        *lock(&self.unlimited) = why.map(str::to_owned);
    }

    /// Makes it unable to tell what a process is held to (`cannot`), as a runtime service of an earlier release.
    pub fn cannot_tell_limits(&self, cannot: bool) {
        *lock(&self.untold) = cannot;
    }

    /// Something of process `id` is stopped for memory, for reaching its own limit or (`own` false) because the server
    /// ran out. The process runs on, unless it is made to `exit` too.
    pub fn stop_for_memory(&self, id: &str, own: bool) {
        let mut memory = lock(&self.memory);
        let (stopped, at_limit) = memory.entry(id.to_owned()).or_default();
        *stopped += 1;
        *at_limit += u64::from(own);
    }

    /// Says process `id` runs as `pids`: until then the runtime cannot tell.
    pub fn set_pids(&self, id: &str, pids: Vec<u32>) {
        lock(&self.pids).insert(id.to_owned(), pids);
    }

    /// Closes `listener` once the runtime is next asked what a process runs as: a program that let go of a port right
    /// after it answered there.
    pub fn let_go_when_asked_for_pids(&self, listener: std::net::TcpListener) {
        lock(&self.let_go).push(listener);
    }

    /// Makes it a runtime that takes apps' calls to each other (decision 0167), as runc does.
    pub fn take_calls(&self) {
        *lock(&self.calls) = true;
    }

    /// Makes it a runtime that cannot snapshot, as one on a server without CRIU.
    pub fn cannot_snapshot(&self, why: &str) {
        *lock(&self.unable) = Some(why.to_owned());
    }

    /// Makes every checkpoint from now on fail, leaving the process running, as CRIU does when it cannot save one.
    pub fn refuse_checkpoints(&self, why: &str) {
        *lock(&self.failing) = Some(why.to_owned());
    }

    /// Makes every restore from now on fail, as one whose port was taken meanwhile does.
    pub fn refuse_restores(&self, why: &str) {
        *lock(&self.refusing) = Some(why.to_owned());
    }

    /// Makes it unable to tell what runs, for `why`, until a test says `None`: everything runs on meanwhile.
    pub fn cannot_list(&self, why: Option<&str>) {
        *lock(&self.unlisted) = why.map(str::to_owned);
    }

    /// The image folders it holds a snapshot in.
    pub fn images(&self) -> Vec<PathBuf> {
        lock(&self.snapshots).keys().cloned().collect()
    }

    /// The processes it restored from a snapshot, in order, rather than started.
    pub fn restored(&self) -> Vec<String> {
        lock(&self.restored).clone()
    }

    /// How a process was started, while the runtime knows it.
    pub fn spec(&self, id: &str) -> Option<ProcessSpec> {
        lock(&self.processes).get(id).map(|(spec, _)| spec.clone())
    }
}

impl Runtime for MemoryRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        self.services.take(spec)?;
        let die = lock(&self.die_on_start).take();
        let mut processes = lock(&self.processes);
        if !matches!(processes.get(&spec.id), Some((_, ProcessStatus::Running))) {
            let status = match &die {
                Some((code, output)) => {
                    lock(&self.output).insert(spec.id.clone(), output.clone());
                    ProcessStatus::Exited { code: Some(*code), output_tail: output.clone() }
                }
                None => {
                    // It begins a new output, as every runtime's does.
                    lock(&self.output).remove(&spec.id);
                    ProcessStatus::Running
                }
            };
            lock(&self.memory).remove(&spec.id);
            processes.insert(spec.id.clone(), (spec.clone(), status));
            drop(processes);
            if let Some(this) = self.as_started.get() {
                (this.0)(&spec.id);
            }
        }
        Ok(())
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        if let Some(reason) = lock(&self.unlimited).clone() {
            return Err(RuntimeError::Limit { id: id.to_owned(), reason });
        }
        if let Some((spec, ProcessStatus::Running)) = lock(&self.processes).get_mut(id) {
            spec.limits = limits;
        }
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        lock(&self.processes).remove(id);
        lock(&self.output).remove(id);
        lock(&self.usage).remove(id);
        lock(&self.used_mb).remove(id);
        lock(&self.memory).remove(id);
        Ok(())
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        if let Some(reason) = lock(&self.unlisted).clone() {
            return Err(RuntimeError::List { reason });
        }
        Ok(lock(&self.processes).iter().map(|(id, (_, status))| (id.clone(), status.clone())).collect())
    }

    fn output_tail(&self, id: &str) -> String {
        lock(&self.output).get(id).cloned().unwrap_or_default()
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        let output = self.output_tail(id);
        let end = output.len() as u64;
        let start = if from > end { 0 } else { from };
        let text = output.get(usize::try_from(start).unwrap_or(0)..).unwrap_or_default().to_owned();
        (text, end)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        lock(&self.processes).contains_key(id).then(|| self.output_tail(id).len() as u64)
    }

    /// Its processes are only records, kept as they are.
    fn hand_over(&self) {}

    fn usage(&self, id: &str) -> Option<Usage> {
        let running = matches!(lock(&self.processes).get(id), Some((_, ProcessStatus::Running)));
        running.then(|| lock(&self.usage).get(id).copied()).flatten()
    }

    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        let limit_mb = lock(&self.processes).get(id)?.0.limits.memory_mb;
        let (stopped, at_limit) = lock(&self.memory).get(id).copied().unwrap_or_default();
        Some(MemoryStops { stopped, at_limit, limit_mb })
    }

    fn held_to(&self, id: &str) -> Option<HeldTo> {
        if *lock(&self.untold) {
            return None;
        }
        let processes = lock(&self.processes);
        let Some((spec, ProcessStatus::Running)) = processes.get(id) else { return None };
        let used_mb = lock(&self.used_mb).get(id).copied().unwrap_or_default();
        Some(HeldTo { limits: spec.limits, used_mb })
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        lock(&self.let_go).clear();
        lock(&self.pids).get(id).cloned()
    }

    fn listening(&self, id: &str) -> Option<bool> {
        lock(&self.deaf).as_ref().map(|deaf| !deaf.contains(id))
    }

    fn takes_calls(&self) -> bool {
        *lock(&self.calls)
    }

    fn snapshots(&self) -> Result<(), String> {
        lock(&self.unable).clone().map_or(Ok(()), Err)
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        let refused = |reason: String| RuntimeError::Snapshot { id: id.to_owned(), reason };
        self.snapshots().map_err(refused)?;
        drop(self.hold_checkpoints());
        if let Some(why) = lock(&self.failing).clone() {
            return Err(refused(why));
        }
        let mut processes = lock(&self.processes);
        let Some((spec, ProcessStatus::Running)) = processes.get(id) else {
            return Err(refused("it is not running".to_owned()));
        };
        lock(&self.snapshots).insert(image.to_path_buf(), spec.clone());
        processes.remove(id);
        lock(&self.memory).remove(id);
        Ok(())
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        let refused = |reason: String| RuntimeError::Restore { id: spec.id.clone(), reason };
        self.snapshots().map_err(refused)?;
        if let Some(why) = lock(&self.refusing).clone() {
            return Err(refused(why));
        }
        let saved = lock(&self.snapshots).get(image).cloned();
        let Some(saved) = saved else { return Err(refused(format!("no snapshot in {}", image.display()))) };
        if (ProcessSpec { limits: spec.limits, ..saved }) != *spec {
            return Err(refused("the snapshot is of the process as it was started another way".to_owned()));
        }
        let mut processes = lock(&self.processes);
        if matches!(processes.get(&spec.id), Some((_, ProcessStatus::Running))) {
            return Err(refused("it is running already".to_owned()));
        }
        processes.insert(spec.id.clone(), (spec.clone(), ProcessStatus::Running));
        lock(&self.restored).push(spec.id.clone());
        Ok(())
    }

    fn runs_services(&self) -> Result<(), String> {
        self.services.run()
    }

    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Ended {
        let process = lock(&self.processes).get(id).cloned();
        self.services.run_in(id, process.as_ref(), words, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::runtime_contract!((MemoryRuntime::default(), ()));

    mod unable {
        use super::*;

        fn unable() -> MemoryRuntime {
            let runtime = MemoryRuntime::default();
            runtime.cannot_snapshot("CRIU is not installed");
            runtime
        }

        weft_testkit::runtime_contract!((unable(), ()));
    }

    #[test]
    fn counts_what_was_stopped_for_memory_until_the_process_starts_again() {
        let runtime = MemoryRuntime::default();
        let dir = weft_testkit::TempDir::new("memory-runtime");
        let spec = weft_testkit::runtime::long_running("prj_1.rev_1.web", &dir);
        runtime.start(&spec).unwrap();
        runtime.stop_for_memory(&spec.id, true);
        runtime.stop_for_memory(&spec.id, false);
        runtime.exit(&spec.id, None, "");
        let limit_mb = spec.limits.memory_mb;
        let told = |stopped, at_limit| Some(MemoryStops { stopped, at_limit, limit_mb });
        assert_eq!(runtime.memory_stops(&spec.id), told(2, 1), "still there once it exited");
        runtime.start(&spec).unwrap();
        assert_eq!(runtime.memory_stops(&spec.id), told(0, 0));
    }

    #[test]
    fn says_what_a_test_makes_a_process_use_while_it_runs() {
        let runtime = MemoryRuntime::default();
        let dir = weft_testkit::TempDir::new("memory-runtime");
        let spec = weft_testkit::runtime::long_running("prj_1.rev_1.web", &dir);
        runtime.start(&spec).unwrap();
        let used = || runtime.held_to(&spec.id).map(|held| held.used_mb);
        assert_eq!(used(), Some(0));
        runtime.set_used_mb(&spec.id, 200);
        assert_eq!(used(), Some(200));
        runtime.exit(&spec.id, None, "");
        assert_eq!(used(), None, "it runs no more");
    }

    #[test]
    fn replaces_a_process_that_exited() {
        let runtime = MemoryRuntime::default();
        let dir = weft_testkit::TempDir::new("memory-runtime");
        let spec = weft_testkit::runtime::long_running("prj_1.rev_1.web", &dir);
        runtime.start(&spec).unwrap();
        runtime.exit("prj_1.rev_1.web", Some(1), "boom");
        assert!(matches!(
            &runtime.processes().unwrap()[..],
            [(_, ProcessStatus::Exited { code: Some(1), .. })]
        ));
        runtime.start(&spec).unwrap();
        assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    }
}
