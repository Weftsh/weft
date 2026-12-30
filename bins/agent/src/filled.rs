//! The apps the disk floor stopped (decision 0185): each written down in `<data>/filled-disk.json` before its processes
//! stop, in the app's turn, which its starts, freezes and wakes take too, so none of them, nor the next agent after a
//! restart, starts it again (`specs/tla/DiskFloor.tla`). A deploy starts its new revision; once the stopped one is no longer
//! routed here, it is forgotten.

use std::collections::{BTreeMap, BTreeSet};

use weft_contracts::Upstreams;
use weft_ports::ProcessStatus;

use super::{Apps, split_id};

impl Apps {
    /// Writes `app` down as stopped, then stops its processes and tells the router, keeping its files. Why goes into
    /// its project's logs: `refusal` says how full the disk is.
    pub(crate) fn stop_for_disk(&self, app: &str, refusal: &str) -> Result<(), String> {
        let _turn = self.turns.of(app);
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

    /// `running_apps`, each with what the output of each of its processes takes of the disk, in bytes: it is written for
    /// the app, outside its folder, and is let go of as it is sent (`weft_os::output`). An app has `None` while the
    /// output of a process of it that runs cannot be sized; one that no longer runs may have none.
    pub(crate) fn running_outputs(&self) -> Option<BTreeMap<String, Option<Vec<u64>>>> {
        let listed = self.listed()?;
        let app = |id: &str| split_id(id).map(|(project, revision, _)| Upstreams::key(project, revision));
        let running = listed.iter().filter(|(_, status)| *status == ProcessStatus::Running);
        let mut outputs: BTreeMap<_, _> =
            running.filter_map(|(id, _)| Some((app(id)?, Some(Vec::new())))).collect();
        for (id, status) in &listed {
            let Some(app) = app(id) else { continue };
            let Some(of_app) = outputs.get_mut(&app) else { continue };
            if let Some(bytes) = self.runtime.output_bytes(id) {
                if let Some(sizes) = of_app {
                    sizes.push(bytes);
                }
            } else if *status == ProcessStatus::Running {
                if self.is_to_say(&["output not sized", id]) {
                    tracing::warn!(process = id, "cannot tell what the output of an app takes of the disk");
                }
                *of_app = None;
            }
        }
        Some(outputs)
    }
}

#[cfg(test)]
#[path = "filled_tests.rs"]
mod tests;
