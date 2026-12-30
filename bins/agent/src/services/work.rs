//! The backup or restore this server is asked to run on a service, beside its steps: the agent of
//! `specs/tla/ServiceOps.tla`. One at a time, on a thread of its own (`backing_up`, `restoring`), so that the service is
//! looked at and answers its apps meanwhile.
//!
//! Which one it begins is on the disk before it begins, so no agent runs it a second time. An agent that starts stops
//! what the one before it left before anything else, and only then says that this work failed. By the end it was told,
//! the work is over here whatever still goes on: a dump on its way to the bucket is let go of, and never said to be there,
//! and one on its way from it is never restored.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use weft_contracts::agent_services::ServiceWhy;
use weft_contracts::{AgentService, AssignedServiceWork, ServiceTask};
use weft_domain::marketplace::WORK_LASTS;
use weft_domain::{ObjectKey, Timestamp};
use weft_folders::Folder;

use super::Again;
use super::backing_up::{self, Dump};
use super::doing::{Command, Doing};
use super::restoring::{self, Expected};
use super::running::Running;
use super::saying::{Stands, WorkEnd, clean, fit};
use super::starting_anew;

/// Holds the id of the work that was begun last.
const BEGUN: &str = "work";
/// How long before the work's end its command is stopped: by the end, nothing of it runs.
const SPARE: Duration = Duration::from_secs(10);
/// The same for a restore that starts the service anew: that may take a minute to stop, and is to run on its old data then.
const SPARE_ANEW: Duration = Duration::from_secs(90);
/// Stops the command under way or left in a service, which has one at a time (decision 2063), and does nothing itself.
const STOPS: &str = "true";
const STOPS_WITHIN: Duration = Duration::from_secs(30);

pub(super) const END_CAME: &str = "it was not done by the end it was given";
const RESTARTED: &str = "the agent on its server started again in the middle of it";
const NOT_RUNNING: &str = "the service does not run";
const NOT_KNOWN: &str = "this release of the agent does not know how to do it";
const CUT_OFF: &str = "the agent stopped in the middle of it";

/// The work of one service, as its thread knows it.
#[derive(Default)]
pub(super) struct Works {
    /// Whether what the agent before this one left is gone.
    swept: bool,
    under_way: Option<UnderWay>,
    /// The one that ended last, which goes with each word on the service.
    ended: Option<(String, WorkEnd)>,
    /// Why what is to go could not be stopped or removed yet, which the log has once.
    stuck: Option<String>,
    /// When what a restore left is removed again, after that failed.
    pub(super) tidies: Again,
    /// When the service is to have one folder again, after that failed.
    pub(super) settles: Again,
}

struct UnderWay {
    /// As it was told then: the bucket's key, which no word may hold, is in this alone once the work is over.
    service: AgentService,
    id: String,
    ends: Instant,
    command: Arc<Command>,
    dump: PathBuf,
    end: Receiver<WorkEnd>,
    /// Why it is over before its thread said how it ended.
    stopped: Option<String>,
    /// Whether it is a restore that starts the service anew, and whether that has begun.
    anew: bool,
    begun: bool,
    /// How it ended, while the service has two folders yet.
    over: Option<WorkEnd>,
}

/// The words of a work's command, what a restore's dump has to be, and where a service that starts anew reads that.
type Asked<'a> = (&'a [String], Option<Expected>, Option<PathBuf>);

fn is_restore(told: &AgentService) -> bool {
    told.work
        .as_ref()
        .is_some_and(|work| matches!(work.task, ServiceTask::Restore { .. } | ServiceTask::StartAnew { .. }))
}

impl Works {
    pub(super) fn ended(&self) -> Option<(&str, WorkEnd)> {
        self.ended.as_ref().map(|(id, end)| (id.as_str(), end.clone()))
    }

    /// Lets go of the work under way, for a service that is not to run: a command that is yet to begin never does.
    /// Whether no command of it is left.
    pub(super) fn let_go(&self) -> bool {
        self.under_way.as_ref().is_none_or(|work| !work.command.let_go())
    }

    /// Whether a restore starts the service anew now.
    pub(super) fn starts_anew(&self) -> bool {
        self.under_way.as_ref().is_some_and(|work| work.begun)
    }
}

/// An agent that stops goes on with no work: what is under way then ends where it is.
impl Drop for Works {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Running {
    /// Looks at the work under way, or begins the one it is told of. `runs` says whether the service's container does:
    /// where it does not, no command runs in it either.
    pub(super) fn tend_work(&mut self, service: &AgentService, runs: bool, now: Instant) {
        if let Some(mut work) = self.works.under_way.take() {
            if work.over.is_none() {
                work.over = self.followed(service, &mut work, runs, now);
            }
            let over = work.over.clone();
            let end = if work.anew {
                over.and_then(|over| self.ended_anew(service, &work.id, over, now))
            } else {
                over
            };
            match end {
                Some(end) => {
                    self.tidy_after(&work.service, &end, runs, now);
                    self.work_ended(service, &work.service, work.id, end);
                }
                None => self.works.under_way = Some(work),
            }
            return;
        }
        if !self.works.swept {
            // Where no work was ever begun, nothing is left of one.
            let is_new = matches!(self.begun(), Ok(None));
            self.works.swept = is_new || self.cleared(runs);
        }
        if !self.works.swept {
            return;
        }
        self.tidy_restore(service, runs, now);
        let Some(work) = &service.work else { return };
        if self.works.ended.as_ref().is_some_and(|(id, _)| *id == work.id) {
            return;
        }
        let took = self.folder.took(&work.id);
        match took
            .and_then(|took| if took { Ok(None) } else { self.begin(service, work, runs, now).map(Some) })
        {
            Ok(Some(under_way)) => self.works.under_way = under_way,
            // The agent before this one did it, and may not have been heard on it.
            Ok(None) => self.work_ended(service, service, work.id.clone(), WorkEnd::Restored),
            Err(why) => self.work_ended(service, service, work.id.clone(), WorkEnd::Failed { why }),
        }
    }

    /// How `work` ended, once it has. What the control plane no longer asks for is over there, whatever this server's
    /// clock says.
    fn followed(
        &mut self,
        service: &AgentService,
        work: &mut UnderWay,
        runs: bool,
        now: Instant,
    ) -> Option<WorkEnd> {
        let is_asked = service.work.as_ref().is_some_and(|asked| asked.id == work.id);
        if work.stopped.is_none() {
            work.stopped = if now >= work.ends || !is_asked {
                Some(END_CAME.to_owned())
            } else if !work.command.is_over() {
                // Where a service starts anew, the dump is among its own files.
                let too_large = || if work.anew { None } else { backing_up::too_large(&work.dump) };
                self.floor.refusal().or_else(too_large)
            } else if is_restore(&work.service) {
                None
            } else {
                // Its dump is on its way, and takes room until it is there.
                match work.end.try_recv() {
                    Err(TryRecvError::Empty) => self.floor.refusal(),
                    ended => {
                        return Some(ended.unwrap_or_else(|_| WorkEnd::Failed { why: CUT_OFF.to_owned() }));
                    }
                }
            };
        }
        if let Some(why) = &work.stopped {
            // A command that had yet to reach the runtime runs after what stops it: it is over once its own call is.
            let is_running = work.command.let_go();
            let is_over = self.cleared(runs && is_running && !work.anew) && work.command.is_over();
            // One whose time ran out as it started anew says what the service printed until then.
            let own = || work.end.try_recv().ok().filter(|_| work.anew && why == END_CAME);
            return is_over.then(|| own().unwrap_or_else(|| WorkEnd::Failed { why: why.clone() }));
        }
        if work.command.lets_begin() {
            work.begun = true;
        }
        match work.end.try_recv() {
            Ok(end) => Some(end),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(WorkEnd::Failed { why: CUT_OFF.to_owned() }),
        }
    }

    /// Begins `work`, or says why it failed. None while the service does not listen, which it may again before the end.
    fn begin(
        &self,
        service: &AgentService,
        work: &AssignedServiceWork,
        runs: bool,
        now: Instant,
    ) -> Result<Option<UnderWay>, String> {
        if self.begun()?.as_ref() == Some(&work.id) {
            return Err(RESTARTED.to_owned());
        }
        // The server's clock is read once: one that is set meanwhile moves no end.
        let left = Timestamp::from_millis(work.until).since(self.apps.now()).min(WORK_LASTS);
        let anew = matches!(work.task, ServiceTask::StartAnew { .. });
        let limit = left.saturating_sub(if anew { SPARE_ANEW } else { SPARE });
        if limit.is_zero() {
            return Err(END_CAME.to_owned());
        }
        let (words, expected, read_at) = self.asked(service, &work.task)?;
        if self.upkeep.is_given_up() {
            return Err(NOT_RUNNING.to_owned());
        }
        if !runs || !matches!(self.said, Some(Stands::Running { .. })) {
            return Ok(None);
        }
        if let Some(full) = self.floor.refusal() {
            return Err(full);
        }
        let object = ObjectKey::parse(&work.object).map_err(|e| format!("its object has no name: {e}"))?;
        let spec = read_at.is_some().then(|| self.spec_anew(service)).transpose()?;
        let dump = match read_at {
            Some(path) => Dump::read_at(&self.folder, &work.id, path),
            None => Dump::of(&self.folder, &work.id),
        };
        let command = Arc::<Command>::default();
        if expected.is_none() {
            // A backup has nothing to do before it.
            command.begins();
        }
        let (path, inside) = (dump.written().to_owned(), dump.inside());
        let doing = Doing {
            service: service.clone(),
            bucket: work.bucket.clone(),
            object,
            words: words.iter().map(|word| word.replace("{path}", &inside)).collect(),
            limit,
            dump,
            command: Arc::clone(&command),
            apps: Arc::clone(&self.apps),
            services: Arc::clone(&self.services),
            buckets: Arc::clone(&self.buckets),
        };
        Folder::open(self.folder.path())
            .and_then(|own| own.write(BEGUN, work.id.as_bytes(), None))
            .map_err(|e| format!("cannot write down that it begins: {e}"))?;
        let (tell, end) = channel();
        let (folder, floor) = (self.folder.clone(), Arc::clone(&self.floor));
        let its_command = Arc::clone(&command);
        let thread = std::thread::Builder::new()
            .spawn(move || {
                let ended = match (&expected, &spec) {
                    (None, _) => backing_up::backed_up(doing),
                    (Some(expected), None) => restoring::restored(doing, expected, &folder, &floor),
                    (Some(expected), Some(spec)) => {
                        starting_anew::started_anew(doing, expected, spec, &folder, &floor)
                    }
                };
                // Nobody listens any more once it was let go of.
                drop(tell.send(ended.unwrap_or_else(|why| WorkEnd::Failed { why })));
                its_command.ended();
            })
            .map_err(|e| format!("it has no thread to run on: {e}"))?;
        self.beside.hold([thread]);
        tracing::info!(service = self.id, work = work.id, "a backup or a restore of a service begins");
        let (service, id) = (service.clone(), work.id.clone());
        Ok(Some(UnderWay {
            service,
            id,
            ends: now + left,
            command,
            dump: path,
            end,
            stopped: None,
            anew,
            begun: false,
            over: None,
        }))
    }

    fn asked<'a>(&self, service: &AgentService, task: &'a ServiceTask) -> Result<Asked<'a>, String> {
        let expected = |bytes: u64, sha256: &String| Some(Expected { bytes, sha256: sha256.clone() });
        Ok(match task {
            ServiceTask::BackUp { command } => (command, None, None),
            ServiceTask::Restore { command, bytes, sha256 } => (command, expected(*bytes, sha256), None),
            ServiceTask::StartAnew { backup_at, bytes, sha256 } => {
                (&[], expected(*bytes, sha256), Some(self.folder.backup_at(service, backup_at)?))
            }
            ServiceTask::Unknown => return Err(NOT_KNOWN.to_owned()),
        })
    }

    /// The id of the work that was begun last, by whichever agent.
    pub(super) fn begun(&self) -> Result<Option<String>, String> {
        match std::fs::read(self.folder.path().join(BEGUN)) {
            Ok(id) => Ok(Some(String::from_utf8_lossy(&id).into_owned())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("cannot read which was begun last: {error}")),
        }
    }

    /// Whether nothing is left of any work: the command that runs in the service is stopped first where `stops`, and
    /// then every dump goes. What fails of it is done at the next look.
    fn cleared(&mut self, stops: bool) -> bool {
        let stopped = if stops {
            self.apps.runtime().run_in(&self.id, &[STOPS.to_owned()], STOPS_WITHIN).map(drop)
        } else {
            Ok(())
        };
        let gone = stopped.map_err(|e| e.to_string()).and_then(|()| backing_up::remove_dumps(&self.folder));
        let stuck = gone.err();
        if let Some(reason) = &stuck
            && self.works.stuck != stuck
        {
            tracing::warn!(service = self.id, %reason, "what a backup or a restore of a service left is still there, trying again");
        }
        self.works.stuck = stuck;
        self.works.stuck.is_none()
    }

    /// Says how the work `id` ended, with how the service stands, where that is known by now. `told` is the service as it
    /// was told with that work.
    fn work_ended(&mut self, service: &AgentService, told: &AgentService, id: String, end: WorkEnd) {
        let end = match end {
            WorkEnd::Failed { why } => WorkEnd::Failed { why: clean(told, why) },
            done => done,
        };
        let is_restore = is_restore(told);
        match &end {
            WorkEnd::Failed { why } => log_failed(&self.id, &id, &fit(told, why.clone()), is_restore),
            _ if is_restore => tracing::info!(service = self.id, work = id, "a service was restored"),
            _ => tracing::info!(service = self.id, work = id, "a service was backed up"),
        }
        self.works.ended = Some((id, end));
        if let Some(stands) = self.said.clone() {
            self.services.saying.say(service, stands, self.works.ended());
        }
    }
}

fn log_failed(service: &str, work: &str, reason: &ServiceWhy, is_restore: bool) {
    if is_restore {
        tracing::warn!(service, work, %reason, "a restore of a service failed");
    } else {
        tracing::warn!(service, work, %reason, "a backup of a service failed");
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
pub(super) mod tests;
