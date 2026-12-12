//! A started server's folder, and the loops of its own that run beside it, which end with it. Every scenario runs on
//! the one runtime of the features' test, so a loop spawned there outlives its scenario unless something stops it.
//! The router's load report did: it wrote `load.json` every 100 ms into a folder its scenario had removed, which the
//! write made again, about 200 such loops by the end of a run, each holding its router and the port it listened on.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::task::AbortHandle;
use weft_testkit::TempDir;

/// Where a server keeps its files. Dropped, its loops stop first, then the folder goes.
#[derive(Debug)]
pub(crate) struct ServerData {
    // Fields drop in the order they are written: the loops before the folder.
    loops: Loops,
    dir: TempDir,
}

impl ServerData {
    pub(crate) fn new(label: &str) -> Self {
        Self { loops: Loops::default(), dir: TempDir::new(label) }
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Stops `task` when the server goes.
    pub(crate) fn hold(&mut self, task: AbortHandle) {
        self.loops.tasks.push(task);
    }

    /// What a loop writes into the folder through, so no write of its own is under way as the folder goes.
    pub(crate) fn writes(&self) -> Writes {
        self.loops.writes.clone()
    }
}

#[derive(Debug, Default)]
struct Loops {
    tasks: Vec<AbortHandle>,
    writes: Writes,
}

impl Drop for Loops {
    fn drop(&mut self) {
        // A write under way finishes first; none starts after.
        *self.writes.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Lets a loop write into its server's folder while the server is there. Stopping a task does not stop a write
/// already under way on another thread, which would make the folder again just after it went.
#[derive(Debug, Clone, Default)]
pub(crate) struct Writes(Arc<Mutex<bool>>);

impl Writes {
    /// Runs `write` unless the server has gone, which `None` says.
    pub(crate) fn run<T>(&self, write: impl FnOnce() -> T) -> Option<T> {
        let gone = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (!*gone).then(write)
    }

    /// Whether the server has gone, and its folder with it.
    pub(crate) fn gone(&self) -> bool {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
