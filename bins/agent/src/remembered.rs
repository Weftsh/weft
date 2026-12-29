//! What the agent keeps on disk about the apps it runs, so the next agent on this server takes them over as
//! they are (decision 0034): the port of each web process, which the router keeps sending to, and how far
//! each process's output reached the control plane, so no line is sent twice or lost.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Remembered {
    /// Each running web process: its `<project>/<revision>` and its port.
    pub(crate) listening: BTreeMap<String, (String, u16)>,
    /// How far each process's output has been sent.
    pub(crate) sent: BTreeMap<String, u64>,
    /// How many replicas each app runs (decision 0035).
    #[serde(default)]
    pub(crate) replicas: BTreeMap<String, super::replicas::ReplicaState>,
    /// How often something of each process was stopped for memory, and its limit reached (`over_memory`).
    #[serde(default)]
    pub(crate) memory: BTreeMap<String, (u64, u64)>,
    /// How often each app went over its memory lately (`over_memory_kept`).
    #[serde(default)]
    pub(crate) over_memory: super::over_memory_kept::Kept,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("apps.json")
}

/// What the last agent here remembered; nothing when there was none, or it cannot be read.
pub(crate) fn load(data_dir: &Path) -> Remembered {
    std::fs::read(path(data_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

impl super::Apps {
    /// Keeps the ports, how far output was sent and what was counted, for the next agent here.
    pub(super) fn remember(&self) {
        let snapshot = || Remembered {
            // Before `memory`, which has a stop first: one kept there and not here is not told again, the other way
            // round it would be counted twice.
            over_memory: self.went_over().clone(),
            listening: self.listening().clone(),
            sent: self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            replicas: self.replica_states().clone(),
            memory: self.memory.counted(),
        };
        if let Err(error) = self.keeper.save(&self.data_dir, snapshot) {
            tracing::error!(%error, "what the next agent takes over was not kept");
        }
    }
}

/// Keeps apps.json for an agent whose threads all remember (the log shipper, replicas, starts, the hand-over),
/// one at a time: two saves at once wrote the same temporary file, so one found it gone, or renamed it while the
/// other was half-way through writing it, and the next agent read nothing.
#[derive(Debug, Default)]
pub(crate) struct Keeper(Mutex<()>);

impl Keeper {
    /// Keeps what `snapshot` gives, written whole or not at all. The snapshot is taken in this save's turn, so
    /// one taken earlier never lands after one taken later.
    pub(crate) fn save(&self, data_dir: &Path, snapshot: impl FnOnce() -> Remembered) -> Result<(), String> {
        let _turn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        save(data_dir, &snapshot())
    }
}

/// Keeps `remembered`, written whole or not at all.
fn save(data_dir: &Path, remembered: &Remembered) -> Result<(), String> {
    let written = serde_json::to_vec(remembered).map_err(std::io::Error::other).and_then(|json| {
        std::fs::create_dir_all(data_dir)?;
        let temp = data_dir.join(".apps.json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, path(data_dir))
    });
    written.map_err(|e| format!("cannot keep apps.json: {e}"))
}

#[cfg(test)]
#[path = "remembered_tests.rs"]
mod tests;
