//! Freezing an app and waking it, as the router asks (decision 0017; `specs/tla/FreezeWake.tla`). Where the
//! runtime can snapshot a process (containers, with CRIU: decision 0052), freezing takes a snapshot of each one a
//! wake would start and waking brings it back where it was, in the order `specs/tla/Snapshots.tla` holds safe.
//! Anywhere else, and whenever a snapshot cannot be taken or restored, frozen means stopped and woken means
//! started again from the build: the PRD's spin-down fallback.
//!
//! Which apps are frozen is kept in `<data>/frozen.json`, written before a process stops and cleared only
//! once its app listens again, so the reconcile loop, and the next agent after a restart, never starts a
//! frozen app. Freezing, waking, launching and restarting one app take turns (`turns`), so none of them acts on
//! what another is halfway through; what is done to different apps does not wait for each other. An app the disk floor stopped (`filled`) is neither frozen nor woken:
//! it stays stopped until a deploy (decision 0185).

use std::collections::BTreeSet;
use std::sync::PoisonError;

use weft_application::{WantedProcess, wanted_processes};
use weft_contracts::{AgentLogLine, Upstreams};
use weft_ports::ProcessStatus;

use super::{Apps, split_id};

impl Apps {
    /// The apps frozen now, for a router that has just started.
    pub(crate) fn frozen_apps(&self) -> Vec<String> {
        self.frozen.list()
    }

    /// Records `app` frozen, then takes a snapshot of each process a wake would start, where the runtime can,
    /// and stops the rest. Any older snapshot is forgotten first.
    pub(crate) fn freeze(&self, app: &str) -> Result<(), String> {
        let _turn = self.turns.of(app);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        // An app the disk floor stopped is stopped already, and stays so (decision 0185).
        if self.is_stopped(project, revision) {
            return Ok(());
        }
        // Not told what runs, it freezes nothing: an app recorded frozen that ran on would be neither served nor stopped.
        let processes = self.runtime.processes().map_err(|e| e.to_string())?;
        let to_snapshot = self.to_snapshot(project, revision);
        for id in &to_snapshot {
            self.forget_snapshot(id)?;
        }
        self.frozen.change(|apps| {
            apps.insert(app.to_owned());
        })?;
        for (id, status) in processes {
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
        let port = self.listening().get(id).map(|(_, port)| *port);
        // Its record is to have it, and it is no other's until then.
        let _claim = port.map(|port| self.claims.keep(port));
        self.listening().remove(id);
        self.retiring_now().remove(id);
        self.tell_of_memory_at_last(id, false);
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
        let _turn = self.turns.of(app);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        // An app moving to or from this server runs where the move says, never woken here meanwhile (decision 0071).
        if self.held_back(app) {
            return Err(format!("{app} is moving between servers: it is not woken here"));
        }
        // A router with the table before still asks for one its team stopped (decision 1829).
        if self.stops().iter().any(|stop| stop.bars(app)) {
            return Err(format!("{app} was stopped by its team: it is not woken here"));
        }
        if self.is_stopped(project, revision) {
            return Err(format!("{app} was stopped for filling its server's disk: a deploy starts it again"));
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
        // Not told what runs, it starts them all: the freeze stopped each, and one still running is replaced.
        let running: BTreeSet<String> = self
            .listed()
            .into_iter()
            .flatten()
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
                self.unpublish(app);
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
    /// it afresh when it has none, and when it cannot be read or restored, which its project's log then says. Its
    /// snapshot is forgotten either way.
    fn bring_back(&self, process: &WantedProcess) -> Result<(), String> {
        // Claimed before its record goes: it is no other's while it is restored.
        let _claim = self.snapshots.port(&process.id).map(|port| self.claims.keep(port));
        let afresh = |could_not: &str, reason: String| {
            let text = format!(
                "could not {could_not} the snapshot of {}, so it starts afresh: {reason}",
                process.id
            );
            self.note(&process.project, &process.revision, "wake", text);
            self.start(process)
        };
        let woken = match self.snapshots.take(&process.id) {
            Ok(None) => self.start(process),
            Ok(Some(record)) => {
                self.restore(process, record.port).or_else(|reason| afresh("restore", reason))
            }
            Err(reason) => afresh("read", reason),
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

    /// Forgets every snapshot of `<project>/<revision>`'s processes. What could not be, for the log.
    pub(crate) fn forget_snapshots_of(&self, project: &str, revision: &str) -> Vec<String> {
        let ids = self.snapshots.of(&format!("{project}.{revision}."));
        ids.iter().filter_map(|id| self.forget_snapshot(id).err()).collect()
    }

    /// Writes a line of the agent's own into `<project>/<revision>`'s logs.
    pub(crate) fn note(&self, project: &str, revision: &str, process: &str, text: String) {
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
