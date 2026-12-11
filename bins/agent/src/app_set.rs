//! A set of this server's apps, by `<project>/<revision>`, kept on disk: those frozen (`frozen.json`, decision 0017),
//! and those the disk floor stopped (`filled-disk.json`, decision 0185). A change is written, atomically, before it
//! counts, so the reconcile loop, and the next agent after a restart, read what was decided.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Debug)]
pub(crate) struct AppSet {
    path: PathBuf,
    apps: Mutex<BTreeSet<String>>,
}

impl AppSet {
    /// What an earlier agent left in `<data>/<file_name>`; nothing if it is not there or not readable.
    pub(crate) fn load(data_dir: &Path, file_name: &str) -> Self {
        let path = data_dir.join(file_name);
        let apps = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, apps: Mutex::new(apps) }
    }

    pub(crate) fn list(&self) -> Vec<String> {
        self.apps.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
    }

    pub(crate) fn contains(&self, app: &str) -> bool {
        self.apps.lock().unwrap_or_else(PoisonError::into_inner).contains(app)
    }

    /// Changes the set with `change` and writes it, atomically, before returning. If it cannot be written,
    /// nothing changes.
    pub(crate) fn change(&self, change: impl FnOnce(&mut BTreeSet<String>)) -> Result<(), String> {
        let mut apps = self.apps.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = apps.clone();
        change(&mut next);
        if next == *apps {
            return Ok(());
        }
        let temp = self.path.with_extension("json.tmp");
        let written = serde_json::to_vec(&next).map_err(std::io::Error::other).and_then(|json| {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, &self.path)
        });
        written.map_err(|e| format!("cannot write {}: {e}", self.path.display()))?;
        *apps = next;
        Ok(())
    }

    /// Forgets the apps nothing routes to any more.
    pub(crate) fn keep_only(&self, routed: &BTreeSet<String>) -> Result<(), String> {
        self.change(|apps| apps.retain(|app| routed.contains(app)))
    }
}
