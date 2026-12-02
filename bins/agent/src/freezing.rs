//! Freezing an app and waking it, as the router asks (decision 0017; `specs/tla/FreezeWake.tla`). While
//! apps run as plain processes, frozen means stopped, and woken means started again from the build: the
//! PRD's spin-down fallback, until the container runtime can checkpoint them.
//!
//! Which apps are frozen is kept in `<data>/frozen.json`, written before a process stops and cleared only
//! once its app listens again, so the reconcile loop, and the next agent after a restart, never starts a
//! frozen app. Freezing, waking, reconciling and launching take turns (`Apps::changes`), so none of them
//! acts on what another is halfway through.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use weft_application::wanted_processes;
use weft_contracts::{AgentLogLine, Upstreams};
use weft_ports::ProcessStatus;

use super::{Apps, split_id};

/// The apps frozen on this server, by `<project>/<revision>`, kept on disk.
#[derive(Debug)]
pub(crate) struct FrozenApps {
    path: PathBuf,
    apps: Mutex<BTreeSet<String>>,
}

impl FrozenApps {
    /// What an earlier agent left in `<data>/frozen.json`; nothing if it is not there or not readable.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("frozen.json");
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
    fn change(&self, change: impl FnOnce(&mut BTreeSet<String>)) -> Result<(), String> {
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

    /// Forgets frozen apps nothing routes to any more.
    pub(crate) fn keep_only(&self, routed: &BTreeSet<String>) -> Result<(), String> {
        self.change(|apps| apps.retain(|app| routed.contains(app)))
    }
}

impl Apps {
    /// The apps frozen now, for a router that has just started.
    pub(crate) fn frozen_apps(&self) -> Vec<String> {
        self.frozen.list()
    }

    /// Records `app` frozen, then stops its processes.
    pub(crate) fn freeze(&self, app: &str) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        self.frozen.change(|apps| {
            apps.insert(app.to_owned());
        })?;
        for (id, _) in self.runtime.processes() {
            if split_id(&id).is_some_and(|(p, r, _)| p == project && r == revision) {
                self.stop(&id);
            }
        }
        self.write_upstreams().map(|_| ())
    }

    /// Starts `app`'s processes, its web process listening, then clears its record. If one cannot start,
    /// the ones that did are stopped, it stays frozen, and why goes into its project's logs: visitors are
    /// told only that it could not start.
    pub(crate) fn wake(&self, app: &str) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        let woken = self.start_frozen(app, project, revision);
        if let Err(reason) = &woken {
            let line = AgentLogLine {
                project: project.to_owned(),
                revision: revision.to_owned(),
                process: "wake".to_owned(),
                at: self.now().as_millis(),
                text: format!("could not wake this app: {reason}"),
            };
            self.notes.lock().unwrap_or_else(PoisonError::into_inner).push(line);
        }
        woken
    }

    fn start_frozen(&self, app: &str, project: &str, revision: &str) -> Result<(), String> {
        let spec =
            self.spec(project, revision).ok_or_else(|| format!("{app} was not built on this server"))?;
        let running: BTreeSet<String> = self
            .runtime
            .processes()
            .into_iter()
            .filter(|(_, status)| *status == ProcessStatus::Running)
            .map(|(id, _)| id)
            .collect();
        // A frozen app wakes with one replica; load adds more.
        let wanted = wanted_processes([(project, revision, &spec)], |_, _| 1);
        let mut started: Vec<String> = Vec::new();
        for process in wanted.iter().filter(|p| !running.contains(&p.id)) {
            if let Err(reason) = self.start(process) {
                for id in &started {
                    self.stop(id);
                }
                return Err(reason);
            }
            started.push(process.id.clone());
        }
        self.frozen.change(|apps| {
            apps.remove(app);
        })?;
        self.write_upstreams().map(|_| ())
    }

    /// Whether the reconcile loop must leave `<project>/<revision>` stopped.
    pub(crate) fn is_frozen(&self, project: &str, revision: &str) -> bool {
        self.frozen.contains(&Upstreams::key(project, revision))
    }
}
