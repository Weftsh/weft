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
}
