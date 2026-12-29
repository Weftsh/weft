//! Keeping a revision's long-running processes (its `web` and `worker` services) running on this server.
//!
//! The runtime starts and stops processes by id and says which are running; what should run, and when,
//! is the agent's decision. Containers are the production runtime: each process sees its own build and the
//! server's system files, and is held to its limits. A runtime over plain processes serves laptops and tests,
//! and holds nothing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use weft_domain::{AppLimits, ImageConfig};

use crate::{CommandOutcome, ServicePort, ServiceProcess};

/// One process to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    /// Unique on this server, and stable for a revision's service: `<project>.<revision>.<service>`.
    pub id: String,
    /// A shell command, as the repository wrote it.
    pub command: String,
    /// The revision's build, which the process may read and write: in a container, the one folder of the
    /// server's it is given, at the one path every build is made at there (decision 0156), with `dir` and any
    /// path in it a variable names at that path, and at the path it has on the server too.
    pub build: PathBuf,
    /// Where it runs: the build, or the folder in it the project's root directory names.
    pub dir: PathBuf,
    /// Its whole environment, beyond what the runtime itself needs (`PATH`, `HOME`).
    pub env: Vec<(String, String)>,
    /// What it may use of the server, which a runtime that holds processes to limits enforces.
    pub limits: AppLimits,
    /// An app built from a Dockerfile (decision 0077). A runtime with containers runs the image itself: its own
    /// root, command and network. A plain-process runtime refuses to start it: an image's ENTRYPOINT must never run
    /// as a host shell command (decision 0207).
    pub image: Option<ImageProcess>,
    /// The folders of the runtime its build ran on (decision 0090), each `bin` first on its `PATH`, in order: a
    /// runtime with containers shows them read-only, at the paths they have on the server.
    pub toolchain: Vec<PathBuf>,
    /// How it calls the other apps of its team by name (decision 0167), where the runtime takes calls
    /// (`Runtime::takes_calls`).
    pub calls: Option<ProcessCalls>,
    /// A service of a team's, such as its database (decision 2051), and no app: `None` for every app. Only a runtime
    /// that runs services starts one (`Runtime::runs_services`).
    pub service: Option<ServiceProcess>,
}

/// What lets an app call the other apps of its team by name, as `http://<project>.internal` (decision 0167).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessCalls {
    /// The port on the server's loopback the router takes this revision's calls on: its own port 80, in a network of
    /// its own, is forwarded there, so the router knows which app called.
    pub port: u16,
    /// The file it is shown as `/etc/hosts`: the server's, with each of the team's projects named `<name>.internal`
    /// at its own loopback. Changed in place as the team's projects change, so a running app sees each new one.
    pub hosts: PathBuf,
    /// The services it is linked to, each on a port in its own network.
    pub services: Vec<ServicePort>,
}

/// An app's image, as a runtime with containers runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageProcess {
    /// The image's filesystem, in the revision's build: the container's root.
    pub rootfs: PathBuf,
    pub config: ImageConfig,
    /// The port on the server's loopback the router reaches it on, forwarded to the port it listens on inside
    /// (`config.port()`).
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessStatus {
    Running,
    /// It stopped by itself: its exit code, if it had one, and the end of its output.
    Exited {
        code: Option<i32>,
        output_tail: String,
    },
}

/// What a running process (and everything it started) has used: its CPU time since it started, and the memory
/// it holds now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub cpu_ms: u64,
    pub memory_mb: u64,
}

/// What the kernel has counted of a process (and everything it started) running out of memory since it started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryStops {
    /// How often something in it was stopped for memory, whether its own limit was reached or the server ran out.
    pub stopped: u64,
    /// How often its own limit was reached.
    pub at_limit: u64,
    /// The limit it is held to now, in MB.
    pub limit_mb: u64,
}

impl MemoryStops {
    /// Whether something in it was stopped since `before` for going over its own limit: one stopped while that limit
    /// was not reached was stopped because the server, or a group of processes above it, ran out. Fewer stops than
    /// `before` are another container's, counted from its start.
    #[must_use]
    pub fn over_since(&self, before: &Self) -> bool {
        let before = if self.stopped < before.stopped { Self::default() } else { *before };
        self.stopped > before.stopped && self.at_limit > before.at_limit
    }
}

/// What a running process (and everything it started) is held to now, and what it uses of that memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldTo {
    pub limits: AppLimits,
    /// The memory it uses without its file cache, in MB: what the kernel could not take back if its limit were lowered.
    /// `Usage::memory_mb` counts that cache.
    pub used_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeError {
    #[error("could not start `{id}`: {reason}")]
    Start { id: String, reason: String },
    #[error("could not stop `{id}`: {reason}")]
    Stop { id: String, reason: String },
    #[error("could not change the limits of `{id}`: {reason}")]
    Limit { id: String, reason: String },
    #[error("could not tell what runs here: {reason}")]
    List { reason: String },
    #[error("could not snapshot `{id}`: {reason}")]
    Snapshot { id: String, reason: String },
    #[error("could not restore `{id}`: {reason}")]
    Restore { id: String, reason: String },
    #[error("could not run a command in `{id}`: {reason}")]
    RunIn { id: String, reason: String },
}

pub trait Runtime {
    /// Starts the process. One already running under this id is left as it is; one that exited is replaced.
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError>;

    /// Stops the process and everything it started, and forgets it. An unknown id is not an error.
    fn stop(&self, id: &str) -> Result<(), RuntimeError>;

    /// Holds a running process to new limits without restarting it: a preview promoted to production gets
    /// production's. A runtime that holds nothing, or an id it does not run, has nothing to do.
    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError>;

    /// Every process it has started and not stopped, running or exited, sorted by id. An error when it cannot tell:
    /// then every process may still be running, and a caller that took it for none would start them all again.
    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError>;

    /// The end of a process's output so far, running or exited; empty for an unknown id.
    fn output_tail(&self, id: &str) -> String;

    /// What a process has printed since byte `from` of its output, and where the next read starts. A
    /// process that was started again begins a new output: a `from` beyond its end reads from the start.
    /// An unknown id has printed nothing.
    ///
    /// The caller is done with everything before `from`, which the runtime may let go of, all but the output's end:
    /// a server's disk never fills with what was sent already. More waiting than the runtime keeps loses its oldest,
    /// and a line in their place says so.
    fn read_output(&self, id: &str, from: u64) -> (String, u64);

    /// What the output it keeps of process `id` takes of the server's disk now, in bytes, for the disk's floor to
    /// count as its app's (decision 0185). `None` once the process is stopped, when its output has gone with it,
    /// and for one it does not know.
    fn output_bytes(&self, id: &str) -> Option<u64>;

    /// Leaves every process running when this runtime goes, for the next one on this server to take over: what
    /// an agent stopping for an upgrade does, so its apps keep serving. A runtime whose processes outlive it
    /// anyway (containers) has nothing to do.
    fn hand_over(&self);

    /// What the running process `id` has used (decision 0054); `None` for a process it does not run, or when
    /// it cannot tell.
    fn usage(&self, id: &str) -> Option<Usage>;

    /// How often the process `id`, running or exited, had something stopped for memory: kept until it is stopped or
    /// started again. `None` when this runtime cannot tell, which is never to be read as none, or does not know `id`.
    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        let _ = id;
        None
    }

    /// The limits the running process `id` is held to now, and the memory it uses without its file cache. Asked of each
    /// process every second, so it starts no program. `None` when this runtime cannot tell either of the two, which
    /// is never to be read as no limit or nothing used, or does not run `id`.
    fn held_to(&self, id: &str) -> Option<HeldTo> {
        let _ = id;
        None
    }

    /// The processes `id` runs as now, by pid: its own and everything it started. What tells its listening socket
    /// from another program's on the same port. `None` when this runtime cannot tell, or does not run `id`.
    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        let _ = id;
        None
    }

    /// Whether the process `id` listens on its port, where its network is its own (an image app's): there a
    /// connection on the server's side is answered by what joins the two networks, and proves nothing. `None`
    /// when this runtime gives `id` no network of its own, for the server's own tables to say.
    fn listening(&self, id: &str) -> Option<bool> {
        let _ = id;
        None
    }

    /// Whether this runtime gives an app's calls to its team's other apps a port of their own (`ProcessSpec::calls`):
    /// one whose apps have networks of their own. One that does not leaves `calls` unused, and its apps reach no
    /// other app by name.
    fn takes_calls(&self) -> bool {
        false
    }

    /// Whether this runtime can snapshot processes on this server, and why not when it cannot: said once as
    /// the agent starts. A runtime that never can keeps this answer.
    fn snapshots(&self) -> Result<(), String> {
        Err("this runtime does not snapshot processes".to_owned())
    }

    /// Stops a running process with its whole state (its memory, its open files, the socket it listens on)
    /// saved in `image`, a folder on this server, and forgets it, for `restore` to take it up where it was:
    /// a freeze that keeps what an app had in memory. A runtime that cannot says why and leaves the process as
    /// it was, for the caller to stop.
    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        let _ = image;
        Err(RuntimeError::Snapshot { id: id.to_owned(), reason: self.snapshots().err().unwrap_or_default() })
    }

    /// Runs again, from `image`, the process `checkpoint` saved there, held to `spec`'s limits as they are
    /// now. Fails, running nothing, when the image is not of the process as `spec` describes it (another
    /// command, other folders or variables) or cannot be restored (its port taken meanwhile): the caller then
    /// starts it afresh.
    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        let _ = image;
        Err(RuntimeError::Restore { id: spec.id.clone(), reason: self.snapshots().err().unwrap_or_default() })
    }

    /// Forgets the snapshot `checkpoint` saved of `id`, where this runtime keeps it itself rather than in the image
    /// it was given (decision 0132): what the caller does to its own image when it no longer wants it. A runtime
    /// that keeps nothing of its own has nothing to do.
    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        let _ = id;
        Ok(())
    }

    /// Whether this runtime can run a service (`ProcessSpec::service`) on this server, and why not when it cannot, in
    /// words for whoever runs the server. A runtime that never can keeps this answer.
    fn runs_services(&self) -> Result<(), String> {
        Err("this runtime does not run services".to_owned())
    }

    /// Runs `words`, a program and its arguments with no shell between, in the running service `id`, as the service's
    /// user: how it ended, with the end of its output. By `limit` nothing it started runs any more. An error when `id`
    /// is no running service: nobody runs a command in an app this way.
    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Result<CommandOutcome, RuntimeError> {
        let _ = (words, limit);
        let reason = self.runs_services().err();
        let reason = reason.unwrap_or_else(|| "this runtime runs no commands in a service".to_owned());
        Err(RuntimeError::RunIn { id: id.to_owned(), reason })
    }
}

/// A shared runtime is a runtime, so a test can keep a handle on what it hands over.
impl<R: Runtime + ?Sized> Runtime for Arc<R> {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        (**self).start(spec)
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        (**self).stop(id)
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        (**self).limit(id, limits)
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        (**self).processes()
    }

    fn output_tail(&self, id: &str) -> String {
        (**self).output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        (**self).read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        (**self).output_bytes(id)
    }

    fn hand_over(&self) {
        (**self).hand_over();
    }

    fn usage(&self, id: &str) -> Option<Usage> {
        (**self).usage(id)
    }

    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        (**self).memory_stops(id)
    }

    fn held_to(&self, id: &str) -> Option<HeldTo> {
        (**self).held_to(id)
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        (**self).pids(id)
    }

    fn listening(&self, id: &str) -> Option<bool> {
        (**self).listening(id)
    }

    fn takes_calls(&self) -> bool {
        (**self).takes_calls()
    }

    fn snapshots(&self) -> Result<(), String> {
        (**self).snapshots()
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        (**self).checkpoint(id, image)
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        (**self).restore(spec, image)
    }

    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        (**self).forget_snapshot(id)
    }

    fn runs_services(&self) -> Result<(), String> {
        (**self).runs_services()
    }

    fn run_in(&self, id: &str, words: &[String], limit: Duration) -> Result<CommandOutcome, RuntimeError> {
        (**self).run_in(id, words, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(stopped: u64, at_limit: u64) -> MemoryStops {
        MemoryStops { stopped, at_limit, limit_mb: 256 }
    }

    #[test]
    fn is_over_its_memory_only_when_its_own_limit_was_reached_as_something_was_stopped() {
        assert!(counted(1, 1).over_since(&MemoryStops::default()));
        assert!(!counted(1, 1).over_since(&counted(1, 1)), "told of already");
        assert!(!counted(2, 1).over_since(&counted(1, 1)), "the server ran out, not the app");
        assert!(!counted(1, 9).over_since(&counted(1, 1)), "at its limit, and nothing was stopped");
    }

    #[test]
    fn counts_a_container_with_fewer_stops_from_its_start() {
        assert!(counted(1, 1).over_since(&counted(3, 40)));
        assert!(!counted(0, 0).over_since(&counted(3, 40)));
    }
}
