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
    ActivityStore, ActivityStoreError, Clock, DeploymentStore, DomainStore, DomainStoreError, Ids, MoveStore,
    ProjectStore, ProjectStoreError, ServerStore, ServerStoreError, SpreadStore,
};

use crate::moving_target::Next;
use crate::only_builds::{BuildsKept, only_builds_here};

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
    /// Never "it has none": nothing is booked, and no drain ends, until it can be read.
    #[error("whether the team has a bucket cannot be read right now")]
    BucketUnread,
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

impl From<ActivityStoreError> for MoveError {
    fn from(error: ActivityStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// What a drain did: the server, how many apps it runs, and the move it began, if it runs any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drained {
    pub server: ServerId,
    pub apps: usize,
    pub moving: Option<Move>,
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
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// A person drains `server`: it takes no new apps, and its apps move to the team's other servers, one at a
    /// time. Refused when its first app fits nowhere, any of them has its only build there, or an app is moving onto
    /// it, leaving it as it was. Draining it again carries on, and takes over a drain of the autoscaler's.
    pub async fn drain<R: DeploymentStore + ?Sized>(
        &self,
        server: &str,
        by: &str,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Drained, MoveError> {
        self.drain_for(server, MoveCause::Drain, by, builds).await
    }

    /// A drain for `cause`. The autoscaler's never drains the team's last active server, one that drains already or one
    /// an app is leaving for memory (and then does nothing: `ServerStore::stand` holds it to that, whatever was booked
    /// since), and moves no production a custom domain pins.
    pub async fn drain_for<R: DeploymentStore + ?Sized>(
        &self,
        server: &str,
        cause: MoveCause,
        by: &str,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Drained, MoveError> {
        let record = self.record(server).await?;
        let moving = self.servers.moving_in(self.team).await?;
        if let Some(arriving) = moving.iter().find(|m| m.to == record.id && m.phase.under_way()) {
            // Refused rather than moved twice: it would arrive only to move off again, or fit nowhere then.
            let app = self.app(&arriving.project, arriving.environment).await?;
            return Err(MoveError::Arriving { server: record.id.to_string(), app });
        }
        let placed = self.apps_on(&record.id).await?;
        let apps = placed.len();
        let (autoscaler, active) = (cause == MoveCause::Autoscaler, record.standing == Standing::Active);
        if autoscaler && (!active || leaves_for_memory(&record.id, &moving)) {
            return Ok(Drained { server: record.id, apps, moving: None });
        }
        if active && apps > 0 {
            // Refused before it stops taking apps: a drain that could move nothing would only strand it.
            self.target_for_next(&record.id, cause).await?;
            // Every app, not the first alone: the drain could never empty it. One leaving already goes on.
            let leaving = |p: &&Placement| moving.iter().any(|m| m.phase.holds_room() && m.of(p));
            self.all_can_go(&record.id, placed.iter().filter(|p| !leaving(p)), builds).await?;
        }
        let stood = active
            && self.servers.stand(&record.id, Standing::Active, Standing::Draining, autoscaler).await?;
        if autoscaler && !stood {
            return Ok(Drained { server: record.id, apps, moving: None });
        }
        if !stood {
            // It drains already, maybe since the look above: from here on for the person who asks.
            self.servers.stand(&record.id, Standing::Draining, Standing::Draining, false).await?;
        }
        let moving = if apps > 0 { self.next(&record.id, cause, by, builds).await? } else { None };
        if apps == 0 {
            self.log(by, format!("drained {}, which runs no apps", record.id), String::new()).await?;
        }
        Ok(Drained { server: record.id, apps, moving })
    }

    /// Books the move of the next app off draining `from`, unless it leaves or takes another now. An app that fits
    /// nowhere, that has its only build there, or that a custom domain pins on the autoscaler's drain, stops the drain:
    /// `from` takes apps again, and the activity log says why. The autoscaler's stops none that a person took over.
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
                if !self.servers.stand(from, Standing::Draining, Standing::Active, own).await? && own {
                    return Ok(None);
                }
                let why = format!("{refused}, and takes apps again");
                self.log(by, format!("stopped draining {from}"), why).await?;
                return Err(refused);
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
        if !self.servers.book(booking.clone()).await? {
            return Ok(None);
        }
        let app = self.app(&booking.project, booking.environment).await?;
        let what = format!("moving {app} from {} to {}", booking.from, booking.to);
        let why = self.why_booked(&booking, placement.memory_mb).await?;
        self.log(by, what, why).await?;
        Ok(Some(booking))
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
                self.servers.names_moved(&moving.id, moving.changed_at).await?;
            } else if moving.window_over(now)
                && self.servers.advance(&moving.id, MoveEvent::End, now, None).await?
            {
                changed = true;
                let app = self.app(&moving.project, moving.environment).await?;
                let what = moved(&app, moving);
                self.log(moving.cause.as_str(), what, "it runs there, and the names point there".to_owned())
                    .await?;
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
        if !self.servers.advance(&moving.id, MoveEvent::Cancel, self.clock.now(), Some(why)).await? {
            return Ok(false);
        }
        // A move off a busy server (decision 0093) left it taking apps: only a drain's stops.
        let autoscaler = moving.cause == MoveCause::Autoscaler;
        let stopped = moving.cause != MoveCause::Memory
            && self.servers.stand(&moving.from, Standing::Draining, Standing::Active, autoscaler).await?;
        let app = self.app(&moving.project, moving.environment).await?;
        let what = format!("stopped moving {app} to {}: it stays on {}", moving.to, moving.from);
        let why = if stopped { format!("{why}; {} takes apps again", moving.from) } else { why.to_owned() };
        self.log(moving.cause.as_str(), what, why).await?;
        Ok(true)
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

    async fn apps_on(&self, server: &ServerId) -> Result<Vec<Placement>, MoveError> {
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

    pub(crate) async fn log(&self, by: &str, what: String, why: String) -> Result<(), MoveError> {
        let entry = Activity {
            team: self.team.clone(),
            at: self.clock.now(),
            by: by.to_owned(),
            what,
            why,
            done: true,
        };
        Ok(self.activity.record(entry).await?)
    }
}

/// Whether an app is leaving `server` for more memory, and does not run on its target yet.
fn leaves_for_memory(server: &ServerId, moves: &[Move]) -> bool {
    moves.iter().any(|m| m.cause == MoveCause::Memory && &m.from == server && m.phase.under_way())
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
