//! Keeping a revision's long-running processes (its `web` and `worker` services) running on this server.
//!
//! The runtime starts and stops processes by id and says which are running; what should run, and when,
//! is the agent's decision. Containers (containerd) are the production runtime; a runtime over plain
//! processes serves laptops and tests.

use std::path::PathBuf;
use std::sync::Arc;

/// One process to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    /// Unique on this server, and stable for a revision's service: `<project>.<revision>.<service>`.
    pub id: String,
    /// A shell command, as the repository wrote it.
    pub command: String,
    /// Where it runs: the revision's build.
    pub dir: PathBuf,
    /// Its whole environment, beyond what the runtime itself needs (`PATH`, `HOME`).
    pub env: Vec<(String, String)>,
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

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeError {
    #[error("could not start `{id}`: {reason}")]
    Start { id: String, reason: String },
    #[error("could not stop `{id}`: {reason}")]
    Stop { id: String, reason: String },
}

pub trait Runtime {
    /// Starts the process. One already running under this id is left as it is; one that exited is replaced.
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError>;

    /// Stops the process and everything it started, and forgets it. An unknown id is not an error.
    fn stop(&self, id: &str) -> Result<(), RuntimeError>;

    /// Every process it has started and not stopped, running or exited, sorted by id.
    fn processes(&self) -> Vec<(String, ProcessStatus)>;

    /// The end of a process's output so far, running or exited; empty for an unknown id.
    fn output_tail(&self, id: &str) -> String;

    /// What a process has printed since byte `from` of its output, and where the next read starts. A
    /// process that was started again begins a new output: a `from` beyond its end reads from the start.
    /// An unknown id has printed nothing.
    fn read_output(&self, id: &str, from: u64) -> (String, u64);

    /// Leaves every process running when this runtime goes, for the next one on this server to take over: what
    /// an agent stopping for an upgrade does, so its apps keep serving. A runtime whose processes outlive it
    /// anyway (containers) has nothing to do.
    fn hand_over(&self);
}

/// A shared runtime is a runtime, so a test can keep a handle on what it hands over.
impl<R: Runtime + ?Sized> Runtime for Arc<R> {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        (**self).start(spec)
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        (**self).stop(id)
    }

    fn processes(&self) -> Vec<(String, ProcessStatus)> {
        (**self).processes()
    }

    fn output_tail(&self, id: &str) -> String {
        (**self).output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        (**self).read_output(id, from)
    }

    fn hand_over(&self) {
        (**self).hand_over();
    }
}
