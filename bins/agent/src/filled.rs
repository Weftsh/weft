//! The apps the disk floor stopped (decision 0185): each written down in `<data>/filled-disk.json` before its processes
//! stop, under the lock the agent's turns, freezes and wakes take, so none of them, nor the next agent after a restart,
//! starts it again (`specs/tla/DiskFloor.tla`). A deploy starts its new revision; once the stopped one is no longer
//! routed here, it is forgotten.

use std::collections::BTreeSet;
use std::sync::PoisonError;

use weft_contracts::Upstreams;
use weft_ports::ProcessStatus;

use super::{Apps, split_id};

impl Apps {
    /// Writes `app` down as stopped, then stops its processes and tells the router, keeping its files. Why goes into
    /// its project's logs: `refusal` says how full the disk is.
    pub(crate) fn stop_for_disk(&self, app: &str, refusal: &str) -> Result<(), String> {
        let _turn = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let (project, revision) = app.split_once('/').ok_or_else(|| format!("`{app}` is not an app"))?;
        // Not told what runs, it stops nothing: an app recorded stopped that ran on would go on filling the disk.
        let processes = self.runtime.processes().map_err(|e| e.to_string())?;
        self.filled.change(|apps| {
            apps.insert(app.to_owned());
        })?;
        for (id, _) in processes {
            if split_id(&id).is_some_and(|(p, r, _)| p == project && r == revision) {
                self.stop(&id);
            }
        }
        let said = format!(
            "stopped this app: it was writing files or output while {refusal}. Its files are kept; deploy again to start it"
        );
        self.note(project, revision, "disk", said);
        self.write_upstreams().map(|_| ())
    }

    /// Whether the disk floor stopped `<project>/<revision>`: nothing starts it here.
    pub(crate) fn is_stopped(&self, project: &str, revision: &str) -> bool {
        self.filled.contains(&Upstreams::key(project, revision))
    }

    /// The apps the disk floor stopped, for the router (`filled_disk` in `upstreams.json`).
    pub(crate) fn stopped_apps(&self) -> BTreeSet<String> {
        self.filled.list().into_iter().collect()
    }

    /// The apps with a process running now, by `<project>/<revision>`; `None` when the runtime cannot tell.
    pub(crate) fn running_apps(&self) -> Option<BTreeSet<String>> {
        let running = self.listed()?.into_iter().filter(|(_, status)| *status == ProcessStatus::Running);
        let app = |id: &str| split_id(id).map(|(project, revision, _)| Upstreams::key(project, revision));
        Some(running.filter_map(|(id, _)| app(&id)).collect())
    }

    /// What the output of each process of `app` takes of the disk, in bytes: it is written for the app, outside its
    /// folder, and is let go of as it is sent (`weft_os::output`).
    pub(crate) fn outputs(&self, app: &str) -> Vec<u64> {
        let processes = self.listed().unwrap_or_default().into_iter();
        let of_app = processes.filter(|(id, _)| {
            split_id(id).is_some_and(|(project, revision, _)| Upstreams::key(project, revision) == app)
        });
        of_app.filter_map(|(id, _)| self.runtime.output_bytes(&id)).collect()
    }
}

#[cfg(test)]
#[path = "filled_tests.rs"]
mod tests;
