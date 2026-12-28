//! Moving apps between servers (decision 0071, `specs/tla/Moves.tla`). A drain, a person's or the autoscaler's, stops a
//! server taking new apps and books its first app's move; `step`, run on a loop, books the next once the server leaves
//! no other, cancels a move that never switched, records when the names moved and ends a move once its forwarding
//! window has passed; `report` takes what the agents say of each move: the target staged the build, the leaving server
//! stopped the app, the target runs it, or the stage failed. `crate::moves_led` leads its visitors there.
//!
//! What keeps it safe is in the store (`MoveStore`): every step is a compare-and-set on the move's phase, and the
//! switch moves the placement in the same step, only on the leaving server's report for this very move.

use weft_domain::{
    Activity, Connection, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, Project,
    ProjectId, ServerId, ServerRecord, Standing, TeamId,
};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DomainStore, DomainStoreError, Ids, Mail, MoveStore, OnlyWhile,
    ProjectStore, ProjectStoreError, ServerStore, ServerStoreError, SpreadStore, TellsOfMoves,
    TellsOfServers, Word,
};

use crate::moving_target::Next;
use crate::only_builds::{BuildsKept, not_in_the_bucket, only_builds_here};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MoveError {
    #[error("no server {0} in this team")]
    NotFound(String),
    #[error("{0} was removed already")]
    Removed(String),
    #[error("{app} fits on no other server ({why}): {server} keeps it")]
    FitsNowhere { server: String, app: String, why: String },
    #[error("{}", only_builds_here(server, apps))]
    OnlyBuildsHere { server: String, apps: Vec<String> },
    /// Not for good, as `OnlyBuildsHere` is: a drain under way waits for the bucket, and asks again.
    #[error("{}", not_in_the_bucket(server, apps))]
    BuildsNotInBucket { server: String, apps: Vec<String> },
    /// Never "it has none": nothing is booked, and no drain ends, until it can be asked.
    #[error("whether the team's bucket holds the builds that would move cannot be told right now")]
    BucketUnread,
    /// The same of an app whose production's row does not read back.
    #[error(
        "{0} cannot be moved right now: its row in `aliases` does not read back, so what it serves is not known"
    )]
    ProductionUnread(String),
    #[error("{app} is moving onto {server}: drain it once {app} runs there")]
    Arriving { server: String, app: String },
    #[error(
        "{app} has a custom domain that reaches it by {server}'s address ({domain}), which only its owner can point \
         at another server: {server} keeps it"
    )]
    Pinned { server: String, app: String, domain: String },
    #[error("where apps run cannot be read right now: {0}")]
    Unavailable(String),
}

impl MoveError {
    /// Whether it says that a server's next app cannot leave it: a drain ends there, and the server takes apps again.
    pub(crate) const fn stops_a_drain(&self) -> bool {
        matches!(self, Self::FitsNowhere { .. } | Self::OnlyBuildsHere { .. } | Self::Pinned { .. })
    }

    /// Whether it says that the next app cannot leave yet, or that this cannot be told now: a drain waits, and asks again.
    pub(crate) const fn holds_up_a_drain(&self) -> bool {
        matches!(self, Self::BucketUnread | Self::BuildsNotInBucket { .. } | Self::ProductionUnread(_))
    }
}

impl From<ServerStoreError> for MoveError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ProjectStoreError> for MoveError {
    fn from(error: ProjectStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<DomainStoreError> for MoveError {
    fn from(error: DomainStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// What a drain did: the server, how many apps it runs, the move it began, if any could go now, and what the activity log
/// says of its beginning, if anything: a person's drain of a server with apps is told of by its first move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drained {
    pub server: ServerId,
    pub apps: usize,
    pub moving: Option<Move>,
    pub told: Option<Activity>,
}

/// What an agent says of a move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveStep {
    /// The target has the app's build.
    Staged,
    /// The leaving server holds the app's requests and has stopped it.
    Stopped,
    /// The target runs the app.
    Running,
    /// The target could not stage the build, and why.
    Failed(String),
}

#[derive(Debug)]
pub struct Moving<'a, S: ?Sized, P: ?Sized, A: ?Sized, D: ?Sized, I: ?Sized, C: ?Sized> {
    /// The team whose servers these are (decision 0041): it moves only that team's apps, onto its servers.
    pub team: &'a TeamId,
    pub servers: &'a S,
    pub projects: &'a P,
    pub activity: &'a A,
    /// Custom domains: the autoscaler moves no production one of them pins (`crate::pinned`).
    pub domains: &'a D,
    /// Whether this control plane publishes Weft's names, so a domain under its zone may follow production.
    pub published: bool,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Books the move of the next app off draining `from`, unless it leaves or takes another now. An app that fits
    /// nowhere, that has its only build there, or that a custom domain pins on the autoscaler's drain, stops the drain:
    /// `from` takes apps again, and the activity log says why. Neither goes by who drained `from` as this turn began: the
    /// store books and stops only while it still drains for `cause` (the autoscaler's stops none that a person took over).
    /// What is said of a booking is read before it, and written in the step that books (`specs/tla/StepTold.tla`).
    pub async fn next<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        cause: MoveCause,
        by: &str,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Option<Move>, MoveError> {
        let Next { app: placement, to, memory_mb } = match self.next_that_can_go(from, cause, builds).await {
            Ok(Some(next)) => next,
            Ok(None) => return Ok(None),
            Err(refused) if refused.stops_a_drain() => {
                let own = cause == MoveCause::Autoscaler;
                let why = format!("{refused}, and takes apps again");
                let word = self.word(by, format!("stopped draining {from}"), why);
                let (is, to) = (Standing::Draining, Standing::Active);
                let stopped = self.servers.stand_telling(self.activity, from, is, to, own, &word).await?;
                // Where it was not, another stopped it, or a person took it over: nothing was stopped here.
                return if own && !stopped { Ok(None) } else { Err(refused) };
            }
            Err(other) => return Err(other),
        };
        let now = self.clock.now();
        let id = MoveId::parse(&self.ids.next("mov")).map_err(|e| MoveError::Unavailable(e.to_string()))?;
        let booking = Move {
            id,
            team: self.team.clone(),
            project: placement.project.clone(),
            environment: placement.environment,
            from: from.clone(),
            to,
            memory_mb,
            phase: MovePhase::Booked,
            cause,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        let app = self.app(&booking.project, booking.environment).await?;
        let why = self.why_booked(&booking, placement.memory_mb).await?;
        let word = self.word(by, going(&app, &booking), why);
        Ok(self.book_telling(&booking, OnlyWhile::Drained, &word).await?.then_some(booking))
    }

    /// Books `booking`, `only` while that holds too, and says so in the same step: whether it could.
    pub(crate) async fn book_telling(
        &self,
        booking: &Move,
        only: OnlyWhile<'_>,
        word: &Word,
    ) -> Result<bool, MoveError> {
        Ok(self.servers.book_telling(self.activity, booking.clone(), only, word).await?)
    }

    /// One turn of the loop over the team's moves: each that never switched in time, or whose target stopped
    /// calling in, is cancelled; the names' move is recorded once seen (`names_published`: whether Weft publishes
    /// names at all; if not, it is recorded once the move is led, as of its last step, and the window runs from the later
    /// of the two); each whose window has passed ends; each leaving spread is taken a step on (`step_spreads`); and
    /// each draining server leaving no app now books its next. Whether it changed where an app runs or is going: a
    /// move cancelled, ended or booked, a spread gone, or a drain stopped.
    pub async fn step<R: DeploymentStore + ?Sized>(
        &self,
        names_published: bool,
        builds: &BuildsKept<'_, R>,
    ) -> Result<bool, MoveError> {
        let now = self.clock.now();
        let mut changed = false;
        let records = self.servers.list(self.team).await?;
        for moving in &self.servers.moving_in(self.team).await? {
            let target_lost =
                records.iter().any(|r| r.id == moving.to && r.connection(now) == Connection::Offline);
            if moving.phase.holds_room() && (moving.overdue(now) || target_lost) {
                let why = if target_lost {
                    format!("{} stopped calling in", moving.to)
                } else {
                    "it did not switch within 45 minutes of its booking".to_owned()
                };
                changed |= self.cancel(moving, &why).await?;
            } else if moving.start_overdue(now) {
                changed |= self.start_unreported(moving).await?;
            } else if moving.led_at.is_some() && moving.names_at.is_none() && !names_published {
                self.servers.names_moved(&moving.id, moving.changed_at).await?; // conditional-write-dropped: already stamped, or the move ended; a later turn reads again
            } else if moving.window_over(now) {
                let app = self.app(&moving.project, moving.environment).await?;
                let why = "it runs there, and the names point there".to_owned();
                changed |= self.advance_telling(moving, MoveEvent::End, moved(&app, moving), why).await?;
            }
        }
        changed |= self.step_spreads(names_published, &records, now).await?;
        // Read again: a move cancelled above stopped its drain, and books nothing more.
        let records = self.servers.list(self.team).await?;
        for draining in records.iter().filter(|r| r.standing == Standing::Draining) {
            changed |= self.drain_on(&draining.id, builds).await?;
        }
        Ok(changed)
    }

    /// Takes what `server`'s agent says of move `id`: only from the move's target (staged, running, failed) or the
    /// server it leaves (stopped), of this team. Whether it moved the move on: a step already taken, or one the move
    /// has gone past, changes nothing.
    pub async fn report(&self, server: &ServerId, id: &MoveId, step: MoveStep) -> Result<bool, MoveError> {
        let Some(moving) = self.servers.find_move(id).await?.filter(|m| &m.team == self.team) else {
            return Ok(false);
        };
        self.take_step(&moving, server, &step).await
    }

    /// A build again for `server` of a revision of `project` that runs as `apps` failed: if it was for a move onto
    /// `server` that still holds room there, the move is cancelled as if `server` had said it could not stage it.
    pub async fn stage_failed(
        &self,
        server: &ServerId,
        project: &ProjectId,
        apps: &[EnvTarget],
        why: &str,
    ) -> Result<bool, MoveError> {
        let moving = self.servers.moving_in(self.team).await?;
        let arriving = moving.into_iter().find(|m| {
            m.phase.holds_room() && &m.to == server && &m.project == project && apps.contains(&m.environment)
        });
        let Some(arriving) = arriving else { return Ok(false) };
        self.report(server, &arriving.id, MoveStep::Failed(why.to_owned())).await
    }

    /// Cancels `moving`, which stops the drain it was part of, if any, as an app that fits nowhere does: the server it
    /// was leaving runs it again and takes apps again. Draining it again tries once more. One for memory is part of none:
    /// a drain that began meanwhile goes on, as a person's does when a move of the autoscaler's is cancelled.
    pub(crate) async fn cancel(&self, moving: &Move, why: &str) -> Result<bool, MoveError> {
        let app = self.app(&moving.project, moving.environment).await?;
        let what = format!("stopped moving {app} to {}: it stays on {}", moving.to, moving.from);
        let by = moving.cause.as_str();
        let frees = self.word(by, what.clone(), format!("{why}; {} takes apps again", moving.from));
        let stays = self.word(by, what, why.to_owned());
        let (log, now) = (self.activity, self.clock.now());
        Ok(self.servers.cancel_telling(log, &moving.id, now, Some(why), &frees, &stays).await?)
    }

    /// Takes `moving` a step on, and says so in the same step (`specs/tla/StepTold.tla`): whether it could.
    pub(crate) async fn advance_telling(
        &self,
        moving: &Move,
        event: MoveEvent,
        what: String,
        why: String,
    ) -> Result<bool, MoveError> {
        let word = self.word(moving.cause.as_str(), what, why);
        let (log, now) = (self.activity, self.clock.now());
        Ok(self.servers.advance_telling(log, &moving.id, event, now, None, &word).await?)
    }

    /// Who drains `server`, as recorded when the drain began. Where an older control plane began it, nothing was: the
    /// newest move booked off it but for memory says, or a person, if none was.
    pub(crate) async fn cause_of(&self, server: &ServerId) -> Result<MoveCause, MoveError> {
        if let Some(by) = self.servers.drained_by(server).await? {
            return Ok(by);
        }
        let off = self.servers.moves_off(server).await?;
        Ok(off.iter().map(|m| m.cause).find(|c| *c != MoveCause::Memory).unwrap_or(MoveCause::Drain))
    }

    pub(crate) async fn record(&self, server: &str) -> Result<ServerRecord, MoveError> {
        let records = self.servers.list(self.team).await?;
        let record = records.into_iter().find(|r| r.id.as_str() == server);
        let record = record.ok_or_else(|| MoveError::NotFound(server.to_owned()))?;
        if record.standing == Standing::Retired {
            return Err(MoveError::Removed(server.to_owned()));
        }
        Ok(record)
    }

    pub(crate) async fn apps_on(&self, server: &ServerId) -> Result<Vec<Placement>, MoveError> {
        Ok(self.servers.placements_in(self.team).await?.into_iter().filter(|p| &p.server == server).collect())
    }

    /// An app in a person's words: `shop's production`, `shop's previews`.
    pub(crate) async fn app(
        &self,
        project: &weft_domain::ProjectId,
        environment: EnvTarget,
    ) -> Result<String, MoveError> {
        Ok(in_words(&self.projects.list(self.team).await?, project, environment))
    }

    /// An entry for a store to write in the step it tells of, mailed to nobody.
    pub(crate) fn word(&self, by: &str, what: String, why: String) -> Word {
        let (team, at, by) = (self.team.clone(), self.clock.now(), by.to_owned());
        Word { entry: Activity { team, at, by, what, why, done: true }, mail: Mail::None }
    }
}

/// What the log says as `booking`, of `app`, is booked.
pub(crate) fn going(app: &str, booking: &Move) -> String {
    format!("moving {app} from {} to {}", booking.from, booking.to)
}

/// What the log says once `moving`, of `app`, is over.
pub(crate) fn moved(app: &str, moving: &Move) -> String {
    format!("{MOVED}{app} from {} to {}", moving.from, moving.to)
}

/// Whether `entry` says that a move is over (`moved`): the end of what was told as it was booked, and no new action.
pub(crate) fn says_moved(entry: &Activity) -> bool {
    entry.what.starts_with(MOVED)
}

const MOVED: &str = "moved ";

/// An app in a person's words, `shop's production` or `shop's previews`, by its project's name among `projects`, or
/// its id where the project is gone.
pub(crate) fn in_words(projects: &[Project], project: &ProjectId, environment: EnvTarget) -> String {
    let name = projects.iter().find(|p| &p.id == project).map_or(project.to_string(), |p| p.name.to_string());
    match environment {
        EnvTarget::Production => format!("{name}'s production"),
        EnvTarget::Preview => format!("{name}'s previews"),
    }
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;
