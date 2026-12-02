//! What the agent keeps on disk about the apps it runs, so the next agent on this server takes them over as
//! they are (decision 0034): the port of each web process, which the router keeps sending to, and how far
//! each process's output reached the control plane, so no line is sent twice or lost.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

/// Keeps `remembered`, written whole or not at all.
pub(crate) fn save(data_dir: &Path, remembered: &Remembered) -> Result<(), String> {
    let written = serde_json::to_vec(remembered).map_err(std::io::Error::other).and_then(|json| {
        std::fs::create_dir_all(data_dir)?;
        let temp = data_dir.join(".apps.json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, path(data_dir))
    });
    written.map_err(|e| format!("cannot keep apps.json: {e}"))
}
