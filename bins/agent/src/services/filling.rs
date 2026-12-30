//! A service on a server whose disk is under its floor (decisions 0185 and 2078, `specs/tla/DiskFloor.tla`): what it has
//! written, and how the floor stops it, where no app grew. That is written down in its folder first and stays there until
//! it has stopped and the disk is above twice the floor, so neither its own thread nor the next agent starts it sooner.
//! Nothing here removes a file of it but its dumps.
//!
//! It is written down in the service's turn, which a start takes too. A stop may take a minute, in which the floor goes on
//! looking at the disk: it has a thread of its own, also for a service this agent was not told of yet.

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use weft_domain::Written;
use weft_folders::{Folder, Kind, Next};
use weft_ports::ProcessStatus;

use super::folders::ServiceFolder;
use super::image;
use super::running::Running;
use crate::Agent;
use crate::apps::Apps;
use crate::disk::{unless_gone, walk};
use crate::disk_floor::MOST_ENTRIES;

/// Why the floor stopped the service, there until it may start again.
const FILLED: &str = "filled-disk";

impl ServiceFolder {
    fn note_filled(&self, why: &str) -> Result<(), String> {
        Folder::open(self.path())
            .and_then(|own| own.write(FILLED, why.as_bytes(), None))
            .map_err(|e| format!("cannot write down that the service was stopped: {e}"))
    }

    /// Why the floor stopped it, if it did and it may not start yet. Where that cannot be read, it did.
    pub(super) fn filled(&self) -> Option<String> {
        match std::fs::read(self.path().join(FILLED)) {
            Ok(why) => Some(String::from_utf8_lossy(&why).into_owned()),
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => None,
            Err(error) => Some(format!("cannot read why the service was stopped: {error}")),
        }
    }

    /// Whether a dump is on the disk, of a backup or a restore in hand or of one that was cut off.
    fn has_dump(&self) -> bool {
        [self.dumps(), self.sending()]
            .iter()
            .any(|dumps| std::fs::read_dir(dumps).is_ok_and(|mut entries| entries.next().is_some()))
    }

    /// The whole of its data and of its folder for dumps, and what changed in its filesystem since that was fetched. A
    /// database writes in place: by what changed, one page written in a file of 1 GB would count as 1 GB. An error where
    /// any of it cannot be looked at: counted as nothing, all of it would read as growth at the next look.
    fn written(&self) -> std::io::Result<Written> {
        let mut written = Written::default();
        for folder in [self.data(), self.dumps()] {
            // Only the folder itself may be missing: one in it that goes as it is walked cuts the walk short.
            if let Some(folder) = unless_gone(Folder::open(&folder))? {
                written = written.and(all_of(&folder)?);
            }
        }
        if let Some(since) = image::fetched_at(self)? {
            let rootfs = Folder::open(&self.rootfs())?;
            walk(&rootfs, since, MOST_ENTRIES, |_| true, |_, bytes| written.count(bytes))?;
        }
        Ok(written)
    }
}

/// Every file in `folder`, however many.
pub(super) fn all_in(folder: &Path) -> std::io::Result<Written> {
    all_of(&Folder::open(folder)?)
}

fn all_of(folder: &Folder) -> std::io::Result<Written> {
    let mut all = Written::default();
    folder.walk(|entry| {
        if entry.kind() == Kind::File {
            // One that is gone by now takes no room.
            all.count(unless_gone(entry.meta())?.map_or(0, |meta| meta.size));
        }
        Ok(Next::In)
    })?;
    Ok(all)
}

/// Has no container of the service `id` left, and the router send nobody there.
fn stopped(apps: &Apps, id: &str) -> Result<(), String> {
    apps.runtime().stop(id).map_err(|e| e.to_string())?;
    apps.service_ports().ended(id)
}

impl Agent {
    /// What each service running here takes of the disk, its output with it; `None` when the runtime cannot tell what
    /// runs. One that is to be stopped and still runs is not counted, and is stopped again. One that cannot be measured
    /// keeps what it had in `before`, its last good look, and is left out where it had none.
    pub(crate) fn services_written(
        &self,
        before: &BTreeMap<String, Written>,
    ) -> Option<BTreeMap<String, Written>> {
        let mut found = BTreeMap::new();
        for (id, status) in self.apps.runtime().processes().ok()? {
            let Ok(folder) = ServiceFolder::of(&self.config.data_dir, &id) else { continue };
            if status != ProcessStatus::Running {
                continue;
            }
            if folder.filled().is_some() {
                self.stop_filled(&id);
                continue;
            }
            let output = self.apps.runtime().output_bytes(&id);
            let output = output.ok_or_else(|| Error::other("the runtime cannot size its output"));
            match folder.written().and_then(|written| Ok((written, output?))) {
                Ok((mut written, output)) => {
                    written.count(output);
                    found.insert(id, written);
                }
                Err(error) => {
                    if self.apps.is_to_say(&["service not measured", &id, &error.to_string()]) {
                        tracing::warn!(service = id, %error, "cannot tell what a service takes of the disk");
                    }
                    if let Some(was) = before.get(&id) {
                        found.insert(id, *was);
                    }
                }
            }
        }
        Some(found)
    }

    /// Whether a service here has a dump on the disk. Under the floor its own thread stops that work (`work`).
    pub(crate) fn has_dumps(&self) -> bool {
        let data = &self.config.data_dir;
        ServiceFolder::all(data).iter().any(|id| ServiceFolder::of(data, id).is_ok_and(|of| of.has_dump()))
    }

    /// Writes the service `id` down as stopped, and has it stopped. `refusal` says how full the disk is.
    pub(crate) fn stop_service_for_disk(&self, id: &str, refusal: &str) {
        match self.note_filled(id, refusal) {
            Ok(()) => {
                tracing::warn!(service = id, error = %refusal, "a service is stopped, which was writing");
                self.stop_filled(id);
            }
            Err(reason) => {
                if self.apps.is_to_say(&["service not stopped", id, refusal, &reason]) {
                    tracing::error!(service = id, error = %refusal, %reason, "could not stop a service, which was writing");
                }
            }
        }
    }

    fn note_filled(&self, id: &str, refusal: &str) -> Result<(), String> {
        let folder = ServiceFolder::of(&self.config.data_dir, id).map_err(|e| e.to_string())?;
        let _turn = self.services.turns.of_if_free(id).ok_or("it is being started")?;
        folder.note_filled(&format!(
            "it was filling its server's disk, and was stopped: {refusal}. Its data is kept. Make room on that disk, or \
             make it larger: once twice that is free, the service starts again by itself"
        ))
    }

    fn stop_filled(&self, id: &str) {
        let (apps, services, id) = (Arc::clone(&self.apps), Arc::clone(&self.services), id.to_owned());
        self.beside.start(move || {
            // Whoever has its turn is stopping it already.
            let Some(_turn) = services.turns.of_if_free(&id) else { return };
            if let Err(reason) = stopped(&apps, &id) {
                tracing::error!(service = id, %reason, "could not stop a service, which was filling the disk");
            }
        });
    }
}

impl Running {
    /// Whether the floor stopped it and it may not start yet. What `is_here` of it then goes first.
    pub(super) fn stays_stopped(&mut self, is_here: bool) -> bool {
        let services = Arc::clone(&self.services);
        let _turn = services.turns.of(&self.id);
        self.filled = self.folder.filled();
        if self.filled.is_none() {
            return false;
        }
        if !is_here
            && self.floor.has_room_again()
            && weft_folders::remove(&self.folder.path().join(FILLED)).is_ok()
        {
            self.filled = None;
            tracing::info!(service = self.id, "the disk has room again for a service it was stopped for");
            return false;
        }
        (self.runs, self.trouble) = (Some(false), None);
        self.unsettled =
            if is_here { stopped(&self.apps, &self.id) } else { self.apps.service_ports().ended(&self.id) }
                .err();
        true
    }
}

#[cfg(test)]
#[path = "filling_tests.rs"]
mod tests;
