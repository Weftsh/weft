//! Freezing an app and waking it, as the router asks (decision 0017; `specs/tla/FreezeWake.tla`). Where the
//! runtime can snapshot a process (containers, with CRIU: decision 0052), freezing takes a snapshot of each one a
//! wake would start and waking brings it back where it was, in the order `specs/tla/Snapshots.tla` holds safe.
//! Anywhere else, and whenever a snapshot cannot be taken or restored, frozen means stopped and woken means
//! started again from the build: the PRD's spin-down fallback.
//!
//! Which apps are frozen is kept in `<data>/frozen.json`, written before a process stops and cleared only
//! once its app listens again, so the reconcile loop, and the next agent after a restart, never starts a
//! frozen app. Freezing, waking, reconciling and launching take turns (`Apps::changes`), so none of them
//! acts on what another is halfway through.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use weft_application::{WantedProcess, wanted_processes};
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

    /// Records `app` frozen, then takes a snapshot of each process a wake would start, where the runtime can,
    /// and stops the rest. Any older snapshot is forgotten first.
    pub(crate) fn freeze(&self, app: &str) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        let to_snapshot = self.to_snapshot(project, revision);
        for id in &to_snapshot {
            self.forget_snapshot(id)?;
        }
        self.frozen.change(|apps| {
            apps.insert(app.to_owned());
        })?;
        for (id, status) in self.runtime.processes() {
            if !split_id(&id).is_some_and(|(p, r, _)| p == project && r == revision) {
                continue;
            }
            if status != ProcessStatus::Running || !to_snapshot.contains(&id) {
                self.stop(&id);
            } else if let Err(reason) = self.snapshot(&id) {
                let text = format!("could not take a snapshot of {id}, so it will start afresh: {reason}");
                self.note(project, revision, "freeze", text);
                self.stop(&id);
            }
        }
        self.write_upstreams().map(|_| ())
    }

    /// The processes a wake would start (the first replica of the web process, and each worker), where the
    /// runtime can take snapshots: never an image app's, whose network pasta joins (decision 0077).
    fn to_snapshot(&self, project: &str, revision: &str) -> BTreeSet<String> {
        let spec = self.runtime.snapshots().ok().and_then(|()| self.spec(project, revision));
        let spec = spec.filter(|spec| spec.image.is_none());
        let Some(spec) = spec else { return BTreeSet::new() };
        wanted_processes([(project, revision, &spec)], |_, _| 1).into_iter().map(|p| p.id).collect()
    }

    /// Checkpoints a running process into its image, then records the image whole, with the process's port.
    fn snapshot(&self, id: &str) -> Result<(), String> {
        let port = self.listening().remove(id).map(|(_, port)| port);
        self.retiring_now().remove(id);
        let image = self.snapshots.image(id);
        let taken = self
            .snapshots
            .prepare()
            .and_then(|()| self.runtime.checkpoint(id, &image).map_err(|e| e.to_string()))
            .and_then(|()| self.snapshots.keep(id, port));
        if taken.is_err() {
            drop(self.forget_snapshot(id));
        }
        taken
    }

    /// Brings `app`'s processes back, its web process listening, then clears its record. If one cannot start,
    /// the ones that did are stopped, it stays frozen, and why goes into its project's logs: visitors are
    /// told only that it could not start.
    pub(crate) fn wake(&self, app: &str) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        // An app moving to or from this server runs where the move says, never woken here meanwhile (decision 0071).
        if self.held_back(app) {
            return Err(format!("{app} is moving between servers: it is not woken here"));
        }
        let woken = self.start_frozen(app, project, revision);
        if let Err(reason) = &woken {
            self.note(project, revision, "wake", format!("could not wake this app: {reason}"));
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
            if let Err(reason) = self.bring_back(process) {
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

    /// Restores a process from its snapshot, its record taken away first so nothing restores it twice; starts
    /// it afresh when it has none or the restore fails. Its snapshot is forgotten either way.
    fn bring_back(&self, process: &WantedProcess) -> Result<(), String> {
        let woken = match self.snapshots.take(&process.id) {
            None => self.start(process),
            Some(record) => self.restore(process, record.port).or_else(|reason| {
                let text = format!(
                    "could not restore the snapshot of {}, so it starts afresh: {reason}",
                    process.id
                );
                self.note(&process.project, &process.revision, "wake", text);
                self.start(process)
            }),
        };
        drop(self.forget_snapshot(&process.id));
        woken
    }

    /// Forgets a process's snapshot: the agent's record and image, then what the runtime keeps of its own (the runtime
    /// service keeps the image itself, decision 0132).
    pub(crate) fn forget_snapshot(&self, id: &str) -> Result<(), String> {
        self.snapshots.discard(id)?;
        self.runtime.forget_snapshot(id).map_err(|e| e.to_string())
    }

    /// Writes a line of the agent's own into `<project>/<revision>`'s logs.
    fn note(&self, project: &str, revision: &str, process: &str, text: String) {
        let line = AgentLogLine {
            project: project.to_owned(),
            revision: revision.to_owned(),
            process: process.to_owned(),
            at: self.now().as_millis(),
            text,
        };
        self.notes.lock().unwrap_or_else(PoisonError::into_inner).push(line);
    }

    /// Whether the reconcile loop must leave `<project>/<revision>` stopped.
    pub(crate) fn is_frozen(&self, project: &str, revision: &str) -> bool {
        self.frozen.contains(&Upstreams::key(project, revision))
    }
}
