//! A command run in a team's service, such as a dump of its database (`Runtime::run_in`): in its container, as its user
//! and with its variables, by `runc exec`. A service has one at a time (`OneAtATime` in `specs/tla/ServiceOps.tla`).
//!
//! Each runs in a cgroup of its own inside the service's, so it is held to what the service is held to, and what is
//! stopped is what it started and nothing of the service's own: a process cannot leave its cgroup, whatever it does to
//! its parent, its session or its signals. Nothing of a command is left once its cgroup is gone, and runc puts no
//! process in one that is gone, however late it comes. The kernel keeps the cgroup when the agent or the runtime service
//! ends in the middle, so the next one finds what was left by it.

use std::collections::BTreeMap;
use std::io::{ErrorKind, PipeReader, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use weft_os::output::{TAIL, ending};
use weft_ports::CommandOutcome;

use crate::delegation::ROOT;
use crate::network;
use crate::procs::Proc;
use crate::runtime::RuncRuntime;
use crate::services;

/// What the name of each command's cgroup begins with, in its service's.
const NAMED: &str = "weft-command-";

/// How often a command is asked whether it has ended.
const LOOK: Duration = Duration::from_millis(20);

/// How long what was killed is waited for, which is next to nothing unless the kernel cannot end it yet.
const GONE_WITHIN: Duration = Duration::from_secs(10);

/// How long a service is given to be seen ending once a command in it failed: the command ends first.
const ENDS_WITHIN: Duration = Duration::from_secs(1);

/// Why a command was stopped before its end.
pub(crate) const STOPPED: &str = "the service stopped meanwhile";
const REPLACED: &str = "it was stopped for the next command in the service, which has one at a time";

const NO_SERVICE: &str = "no service runs under this id";

/// Why a command was stopped, once it was.
type Why = Arc<OnceLock<&'static str>>;

/// The commands a runtime runs in its services.
#[derive(Debug, Default)]
pub(crate) struct Commands {
    /// How many were begun: each has a number of its own.
    begun: AtomicU64,
    /// Held while one takes the place of the last: two that come at once begin one after the other.
    turn: Mutex<()>,
    /// The one in each service.
    under_way: Mutex<BTreeMap<String, Why>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `words` in the service `id` for at most `limit` from their start, and answers how they ended, or why they did not
/// run to their end.
pub(crate) fn run(
    runtime: &RuncRuntime,
    id: &str,
    words: &[String],
    limit: Duration,
) -> Result<CommandOutcome, String> {
    run_while(runtime, id, words, |ran| limit.saturating_sub(ran))
}

/// As `run`, with the time the command still has once it `ran` that long said by `left`: none stops it.
fn run_while(
    runtime: &RuncRuntime,
    id: &str,
    words: &[String],
    left: impl Fn(Duration) -> Duration,
) -> Result<CommandOutcome, String> {
    services::run_here(runtime)?;
    if !runtime.known().contains(id) || !services::is_one(&runtime.bundle(id)) {
        return Err(NO_SERVICE.to_owned());
    }
    let first = network::first_pid(runtime, id).and_then(Proc::now).ok_or(NO_SERVICE)?;
    let command = Running::begin(runtime, id)?;
    let ran = command.run(words, left);
    clear(&command.group)?;
    match (&ran, command.why.get()) {
        (Ok(ended), _) if ended.succeeded => ran,
        (_, Some(why)) => Err((*why).to_owned()),
        (Ok(ended), _) if ended.timed_out => ran,
        _ if ended_within(&first, ENDS_WITHIN) => Err(STOPPED.to_owned()),
        _ => ran,
    }
}

/// Stops what runs in the service `id` beside its own processes, for `why`: the command under way, and whatever one
/// that an earlier runtime ran has left.
pub(crate) fn end(runtime: &RuncRuntime, id: &str, why: &'static str) -> Result<(), String> {
    if let Some(command) = held(&runtime.commands.under_way).get(id) {
        // One that was stopped already keeps the reason it was.
        let _ = command.set(why);
    }
    let (within, _) = cgroup(runtime, id)?;
    let left = std::fs::read_dir(within).into_iter().flatten().flatten();
    left.filter(|entry| entry.file_name().to_string_lossy().starts_with(NAMED))
        .try_for_each(|entry| clear(&entry.path()))
}

/// A command from its beginning on; dropped, it is no longer its service's.
struct Running<'a> {
    runtime: &'a RuncRuntime,
    id: &'a str,
    /// Its cgroup, and how `runc exec` is told of it.
    group: PathBuf,
    named: String,
    /// Where runc writes the pid of its first process, once that has started.
    pid: PathBuf,
    why: Why,
}

impl<'a> Running<'a> {
    fn begin(runtime: &'a RuncRuntime, id: &'a str) -> Result<Self, String> {
        let commands = &runtime.commands;
        let _turn = held(&commands.turn);
        end(runtime, id, REPLACED)?;
        let name = format!("{NAMED}{}", commands.begun.fetch_add(1, Ordering::Relaxed));
        let (within, controller) = cgroup(runtime, id)?;
        let command = Self {
            runtime,
            id,
            group: within.join(&name),
            named: format!("{controller}{name}"),
            pid: runtime.bundle(id).join(&name),
            why: Why::default(),
        };
        held(&commands.under_way).insert(id.to_owned(), Arc::clone(&command.why));
        // An earlier runtime counted from the same number.
        drop(std::fs::remove_file(&command.pid));
        // A service stopped from here on stops this command too; one that was stopped before is no longer known.
        let made = std::fs::create_dir(&command.group);
        if !runtime.known().contains(id) {
            drop(clear(&command.group));
            return Err(STOPPED.to_owned());
        }
        made.map_err(|e| format!("cannot make {}: {e}", command.group.display()))?;
        Ok(command)
    }

    /// Runs `words` until their first process ends, or it has no time `left` after what it ran.
    fn run(&self, words: &[String], left: impl Fn(Duration) -> Duration) -> Result<CommandOutcome, String> {
        let begun = Instant::now();
        let cannot = |e: std::io::Error| format!("cannot run runc: {e}");
        let (said, printed) = std::io::pipe().map_err(cannot)?;
        let (tell, told) = mpsc::channel();
        let read = move || drop(tell.send(end_of(said)));
        std::thread::Builder::new().spawn(read).map_err(cannot)?;
        let mut exec = self.runtime.runc();
        exec.args(["exec", "--cgroup", &self.named, "--pid-file"]).arg(&self.pid).arg(self.id).args(words);
        exec.stdin(Stdio::null()).stdout(printed.try_clone().map_err(cannot)?).stderr(printed);
        let mut child = exec.process_group(0).spawn().map_err(cannot)?;
        // It holds the pipe open, whose end is the end of the output.
        drop(exec);
        let mut first = None;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(cannot)? {
                break Some(status);
            }
            let left = left(begun.elapsed());
            if left.is_zero() {
                break None;
            }
            // runc waits for whatever holds the output open, which may be something the command left running.
            if self.first_ended(&mut first) {
                kill(&self.group);
            }
            std::thread::sleep(left.min(LOOK));
        };
        if status.is_none() {
            let gone = clear(&self.group);
            weft_os::wait_within(&mut child, GONE_WITHIN).map_err(cannot)?;
            gone?;
        }
        let output_tail = told.recv_timeout(GONE_WITHIN).unwrap_or_default();
        if status.is_some() && !self.pid.exists() {
            return Err(output_tail);
        }
        let exit_code = status.and_then(|status| status.code());
        let succeeded = exit_code == Some(0);
        Ok(CommandOutcome { succeeded, exit_code, timed_out: status.is_none(), output_tail })
    }

    /// Whether its first process has started and ended; `first` keeps which it is from one look to the next.
    fn first_ended(&self, first: &mut Option<Proc>) -> bool {
        if first.is_none() {
            let pid = std::fs::read_to_string(&self.pid).ok().and_then(|pid| pid.trim().parse().ok());
            let Some(pid) = pid else { return false };
            *first = Proc::now(pid);
        }
        first.is_none_or(|first| !first.runs())
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.pid));
        let mut under_way = held(&self.runtime.commands.under_way);
        if under_way.get(self.id).is_some_and(|why| Arc::ptr_eq(why, &self.why)) {
            under_way.remove(self.id);
        }
    }
}

/// The cgroup of the service `id` that its commands' own are made in, and what `runc exec --cgroup` puts before the name
/// of one there. Of cgroup v1's, one is enough to hold a command's processes together: in the others they are in the
/// service's.
fn cgroup(runtime: &RuncRuntime, id: &str) -> Result<(PathBuf, &'static str), String> {
    let parent = runtime.cgroups.as_ref().map_err(Clone::clone)?.trim_start_matches('/');
    let v2 = Path::new(ROOT).join(parent).join(id);
    if v2.join("cgroup.procs").exists() {
        return Ok((v2, ""));
    }
    Ok((Path::new(ROOT).join("pids").join(parent).join(id), "pids:"))
}

/// Kills all that runs in the cgroup `group` and removes it: until it is gone, something may still join it.
fn clear(group: &Path) -> Result<(), String> {
    let begun = Instant::now();
    loop {
        kill(group);
        match std::fs::remove_dir(group) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) if begun.elapsed() >= GONE_WITHIN => {
                return Err(format!("a command that was stopped does not end: {}: {e}", group.display()));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Sends `KILL` to all that runs in the cgroup `group`: at once on cgroup v2, one by one on v1.
fn kill(group: &Path) {
    if std::fs::write(group.join("cgroup.kill"), "1").is_ok() {
        return;
    }
    let running = || {
        let pids = std::fs::read_to_string(group.join("cgroup.procs")).unwrap_or_default();
        pids.lines().filter_map(|pid| pid.trim().parse().ok().and_then(Pid::from_raw)).collect::<Vec<_>>()
    };
    for pid in running() {
        // Held before it is looked for again: a process given its pid since is not in the cgroup.
        if let Ok(process) = pidfd_open(pid, PidfdFlags::empty())
            && running().contains(&pid)
        {
            let _ = pidfd_send_signal(&process, Signal::KILL);
        }
    }
}

/// Whether `process` has ended, or does before `limit` has passed.
fn ended_within(process: &Proc, limit: Duration) -> bool {
    let begun = Instant::now();
    while process.runs() {
        if begun.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(LOOK);
    }
    true
}

/// The end of what `said` brings until nothing holds its other side.
fn end_of(mut said: PipeReader) -> String {
    let (mut kept, mut chunk) = (Vec::new(), [0u8; 8192]);
    loop {
        match said.read(&mut chunk) {
            Ok(0) => return ending(&kept),
            Ok(read) => {
                kept.extend_from_slice(chunk.get(..read).unwrap_or_default());
                kept.drain(..kept.len().saturating_sub(TAIL + 1));
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return ending(&kept),
        }
    }
}

#[cfg(test)]
#[path = "service_commands_tests.rs"]
pub(crate) mod tests;
