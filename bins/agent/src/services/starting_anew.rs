//! One restore of a service whose template has it read its backup only as it starts (`RestoreBy::StartAnew`): it stops,
//! and starts on a new folder with the checked backup in it, beside the one its data is in. That one is not touched until
//! the service listens on the new one, which then takes its place in two steps: the old one is put aside, and the new one
//! gets its name. It is the same container by the same id, so it has one folder at a time, its port and its name.
//!
//! The agent may be gone at any point (`Holds` in `specs/tla/ServiceFolders.tla`). The names of the folders say to the next
//! one which of them holds the data: `data`, or, where there is none, `data.before`. So nothing is done for a service
//! while there are two, but to have one again (`settles`): where the new one had not taken the place, the service stops and
//! goes on with the data it had.

use std::io::Error;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use weft_application::ServiceKnown;
use weft_contracts::{AgentService, StartStep};
use weft_folders::Folder;
use weft_ports::{ProcessSpec, ProcessStatus};

use super::Again;
use super::doing::Doing;
use super::folders::ServiceFolder;
use super::health;
use super::restarting::{Printed, Upkeep, said_with};
use super::restoring::{Expected, fetched};
use super::running::{DUMPS, Running};
use super::saying::{Stands, WorkEnd};
use super::work::END_CAME;
use crate::apps::Apps;
use crate::disk::unless_gone;
use crate::disk_floor::FloorWatch;
use crate::held::EVERY;

/// The new folder, until it takes the place of `data`.
const NEXT: &str = "data.next";
/// The old one, from right before that until it is removed.
const BEFORE: &str = "data.before";
/// Holds the id of the restore whose folder took the place last.
const TOOK: &str = "restored";

const ANEW: &str = "it starts anew from a backup";

impl ServiceFolder {
    pub(super) fn next(&self) -> PathBuf {
        self.path().join(NEXT)
    }

    fn before(&self) -> PathBuf {
        self.path().join(BEFORE)
    }

    /// Whether its data is in the one folder it has.
    pub(super) fn is_settled(&self) -> bool {
        matches!((is_there(&self.next()), is_there(&self.before())), (Ok(false), Ok(false)))
    }

    /// Whether the folder that the restore `work` filled took the place of the service's data.
    pub(super) fn took(&self, work: &str) -> Result<bool, String> {
        unless_gone(std::fs::read(self.path().join(TOOK)))
            .map(|took| took.is_some_and(|took| took == work.as_bytes()))
            .map_err(|e| format!("cannot read whether the service was restored: {e}"))
    }

    /// Where on the server the backup is put for the service to find it at `backup_at`: in its new folder, or in the one
    /// for its dumps. It is shown no other.
    pub(super) fn backup_at(&self, service: &AgentService, backup_at: &str) -> Result<PathBuf, String> {
        let names = |rest: &Path| rest.components().all(|part| matches!(part, Component::Normal(_)));
        let under = |top: &str| Path::new(backup_at).strip_prefix(top).ok().filter(|rest| names(rest));
        let deep = |rest: &Path| rest.components().count();
        if let Some(rest) = under(&service.data).filter(|rest| deep(rest) > 0) {
            return Ok(self.next().join(rest));
        }
        // The service may write there, so no folder of it is gone through.
        under(DUMPS)
            .filter(|rest| deep(rest) == 1)
            .map(|rest| self.dumps().join(rest))
            .ok_or_else(|| format!("the service is shown no folder with {backup_at} in it"))
    }

    /// Has the new folder take the place of the old one, which is put aside.
    fn takes_the_place(&self) -> std::io::Result<()> {
        let own = Folder::open(self.path())?;
        // All that is in the new one is on the disk before the old one gives way: a power cut finds one of them whole.
        rustix::fs::syncfs(&own)?;
        moved(self.path(), &self.data(), &self.before())?;
        moved(self.path(), &self.next(), &self.data())
    }

    /// Has one folder again where there are two, by their names alone. The service is `stopped` first, unless the new one
    /// took the place already: then the old one goes, and it is written down that the restore `work` is done.
    fn settled(&self, work: &str, stopped: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let cannot = |e: Error| format!("cannot settle which folder its data is in: {e}");
        let has_before = is_there(&self.before()).map_err(cannot)?;
        if has_before && is_there(&self.data()).map_err(cannot)? {
            return Folder::open(self.path())
                .and_then(|own| own.write(TOOK, work.as_bytes(), None))
                .and_then(|()| weft_folders::remove(&self.before()))
                .map_err(cannot);
        }
        stopped()?;
        if has_before {
            moved(self.path(), &self.before(), &self.data()).map_err(cannot)?;
        }
        weft_folders::remove(&self.next()).map_err(cannot)
    }
}

fn is_there(path: &Path) -> std::io::Result<bool> {
    unless_gone(std::fs::symlink_metadata(path)).map(|found| found.is_some())
}

/// Gives the folder `from` the name `to`, both in `own`, on the disk before it answers.
fn moved(own: &Path, from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)?;
    std::fs::File::open(own)?.sync_all()
}

/// Has no container of the service left, and the router send nobody there.
fn stopped(apps: &Apps, id: &str) -> Result<(), String> {
    apps.runtime().stop(id).map_err(|e| e.to_string())?;
    apps.service_ports().ended(id)
}

/// Goes as far as it comes, until the new folder is in its place or something is wrong. What it leaves then is the
/// service's own thread's to settle, as it is where the agent restarts.
#[expect(clippy::needless_pass_by_value, reason = "its dump is off the disk before there is an end to tell")]
pub(super) fn started_anew(
    doing: Doing,
    expected: &Expected,
    spec: &ProcessSpec,
    folder: &ServiceFolder,
    floor: &FloorWatch,
) -> Result<WorkEnd, String> {
    let left = fetched(&doing, expected, folder, floor)?;
    let until = Instant::now() + left;
    if left.is_zero() || !doing.may_begin() {
        return Err(END_CAME.to_owned());
    }
    let next = folder.next();
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&next)
        .and_then(|()| doing.dump.written().parent().map_or(Ok(()), std::fs::create_dir_all))
        .map_err(|e| format!("cannot make a new folder for its data: {e}"))?;
    doing.dump.handed_over()?;
    starts(&doing, spec, folder)?;
    listens(&doing, spec, until)?;
    folder.takes_the_place().map_err(|e| format!("cannot put the new data in the place of the old: {e}"))?;
    Ok(WorkEnd::Restored)
}

/// Starts it on the new folder, once it has stopped.
fn starts(doing: &Doing, spec: &ProcessSpec, folder: &ServiceFolder) -> Result<(), String> {
    let _turn = doing.services.turns.of(&spec.id);
    stopped(&doing.apps, &spec.id)?;
    if let Some(filled) = folder.filled() {
        return Err(filled);
    }
    doing.apps.runtime().start(spec).map_err(|e| format!("it does not start anew: {e}"))
}

/// Waits until it listens. Why it does not has the end of what it printed.
fn listens(doing: &Doing, spec: &ProcessSpec, until: Instant) -> Result<(), String> {
    let (runtime, service) = (doing.apps.runtime(), &doing.service);
    let port = spec.service.as_ref().map(|service| service.port).unwrap_or_default();
    let mut printed = Printed::default();
    loop {
        printed.read(runtime, &spec.id);
        if doing.is_let_go() {
            return Err(said_with(END_CAME.to_owned(), &printed.quoted(service)));
        }
        // While the runtime cannot say what runs, it may run.
        let listed = runtime.processes().ok();
        let is = listed.map(|all| all.into_iter().find_map(|(id, is)| (id == spec.id).then_some(is)));
        let why = match is {
            Some(None) => return Err("started anew from the backup, its container is gone".to_owned()),
            Some(Some(ProcessStatus::Exited { code, output_tail })) => {
                let why = printed.why_ended(service, code, &output_tail);
                return Err(format!("started anew from the backup, {why}"));
            }
            Some(Some(ProcessStatus::Running)) => {
                match health::look(runtime, &spec.id, &service.check, port) {
                    Ok(()) => return Ok(()),
                    Err(why) => why,
                }
            }
            None => "this server cannot tell whether it runs",
        };
        if Instant::now() >= until {
            let why = format!("started anew from the backup, it did not listen in time: {why}");
            return Err(said_with(why, &printed.quoted(service)));
        }
        std::thread::sleep(EVERY);
    }
}

impl Running {
    /// How it runs on the new folder, for a restore that starts it anew: as it runs now, but for that.
    pub(super) fn spec_anew(&self, service: &AgentService) -> Result<ProcessSpec, String> {
        if let Some(why) = &service.cannot_start {
            return Err(format!("it cannot be started again: {}", why.as_str()));
        }
        let image = self.image.kept(&service.image).ok_or("the image it is to run is not here yet")?;
        let port = self.apps.service_ports().of(&self.id).ok_or("it has no port here")?;
        let mut spec = self.spec(service, image, port);
        if let Some(runs) = &mut spec.service {
            runs.data.on_server = self.folder.next();
        }
        Ok(spec)
    }

    /// How the restore `work`, which starts the service anew and is `over`, ended, once there is one folder again.
    pub(super) fn ended_anew(
        &mut self,
        service: &AgentService,
        work: &str,
        over: WorkEnd,
        now: Instant,
    ) -> Option<WorkEnd> {
        if !self.folder.is_settled() && !self.settles(service, now) {
            return None;
        }
        // It took the place or it did not, whoever let go of the restore meanwhile.
        Some(match (self.folder.took(work), over) {
            (Ok(true), _) => WorkEnd::Restored,
            (Ok(false), WorkEnd::Failed { why }) | (Err(why), _) => WorkEnd::Failed { why },
            (Ok(false), _) => {
                WorkEnd::Failed { why: "its new data did not take the place of the old".to_owned() }
            }
        })
    }

    /// Whether the service has one folder again, where a restore left two. Nothing starts it before that, or it could run
    /// on the wrong one, and what fails of it is tried again.
    pub(super) fn settles(&mut self, service: &AgentService, now: Instant) -> bool {
        if !self.works.settles.is_due(now) {
            return false;
        }
        let settled = self.begun().and_then(|work| {
            self.folder.settled(&work.unwrap_or_default(), || stopped(&self.apps, &self.id))
        });
        match settled {
            Ok(()) => {
                self.works.settles = Again::default();
                // Whatever it was before, it is a start of its own that comes next.
                (self.upkeep, self.runs, self.trouble) =
                    (Upkeep::new(ServiceKnown::Listened), Some(false), None);
                self.printed = Printed::default();
                true
            }
            Err(why) => {
                self.works.settles.failed(now);
                self.say_anew(service, why);
                false
            }
        }
    }

    pub(super) fn say_it_starts_anew(&mut self, service: &AgentService) {
        self.say_anew(service, ANEW.to_owned());
    }

    fn say_anew(&mut self, service: &AgentService, why: String) {
        self.say(service, Stands::Starting { step: StartStep::Starting, why: Some(why) });
    }
}

#[cfg(test)]
#[path = "starting_anew_tests.rs"]
mod tests;
