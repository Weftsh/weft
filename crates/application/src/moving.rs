//! Moving apps between servers (decision 0071, `specs/tla/Moves.tla`). A drain, a person's or the autoscaler's,
//! stops a server taking new apps and books its first app's move; `step`, run on a loop, books the next once the
//! server leaves no other, cancels a move that never switched, records when the names moved and ends a move once
//! its forwarding window has passed; `report` takes what the agents say of each move: the target staged the build,
//! the leaving server stopped the app, the target runs it, or the stage failed.
//!
//! What keeps it safe is in the store (`MoveStore`): every step is a compare-and-set on the move's phase, and the
//! switch moves the placement in the same step, only on the leaving server's report for this very move. A step the
//! team is told of is written with its entry, both or neither (`crate::moving_steps`).

use weft_domain::moves::{busy, with_bookings};
use weft_domain::spreads::with_spreads;
use weft_domain::{
    Activity, Connection, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Need, Project, ProjectId,
    ServerId, ServerRecord, Standing, TeamId, capacities, place,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, Clock, DomainStore, DomainStoreError, Ids, PoolStep, ProjectStore,
    ProjectStoreError, ServerStoreError, Stepped, TellsOfThePool,
};

use crate::moving_steps::saying;
use crate::moving_words::{and_leaving, drained_in_words};
use crate::pinned::pinned_productions;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MoveError {
    #[error("no server {0} in this team")]
    NotFound(String),
    #[error("{0} was removed already")]
    Removed(String),
    #[error("{app} fits on no other server ({why}): {server} keeps it")]
    FitsNowhere { server: String, app: String, why: String },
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

/// What a drain did: the server, how many apps it runs, the move it began, if it runs any, and, by name, the apps it
/// serves a spread of for another server (decision 0178), which leave it over the next minutes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drained {
    pub server: ServerId,
    pub apps: usize,
    pub moving: Option<Move>,
    pub leaving: Vec<String>,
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
    S: TellsOfThePool<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// A person drains `server`: it takes no new apps, and its apps move to the team's other servers, one at a
    /// time. Refused when its first app fits nowhere, or an app is moving onto it, leaving it as it was. Draining it
    /// again carries on.
    pub async fn drain(&self, server: &str, by: &str) -> Result<Drained, MoveError> {
        self.drain_for(server, MoveCause::Drain, by).await
    }

    /// A drain for `cause`. The autoscaler's never drains the team's last active server (and then does nothing),
    /// and moves no production a custom domain pins.
    pub async fn drain_for(&self, server: &str, cause: MoveCause, by: &str) -> Result<Drained, MoveError> {
        let record = self.record(server).await?;
        let moving = self.servers.moving().await?;
        if let Some(arriving) = moving.iter().find(|m| m.to == record.id && m.phase.under_way()) {
            // Refused rather than moved twice: it would arrive only to move off again, or fit nowhere then.
            let app = self.app(&arriving.project, arriving.environment).await?;
            return Err(MoveError::Arriving { server: record.id.to_string(), app });
        }
        let apps = self.servers.placements().await?.iter().filter(|p| p.server == record.id).count();
        let leaving = self.served_for_others(&record.id).await?;
        let mut told = false;
        if record.standing == Standing::Active {
            // Refused before it stops taking apps: a drain that could move nothing would only strand it.
            let first = if apps > 0 { self.next_off(&record.id, cause).await? } else { None };
            let keep_one = cause == MoveCause::Autoscaler;
            let to_go = (apps, leaving.as_slice());
            let drained = self.begin(&record.id, keep_one, first.as_ref(), to_go, by).await?;
            if drained.as_ref().is_some_and(|stepped| stepped.booked) || (keep_one && drained.is_none()) {
                let moving = first.filter(|_| drained.is_some());
                return Ok(Drained { server: record.id, apps, moving, leaving });
            }
            told = drained.is_some();
        }
        let moving = if apps > 0 { self.next(&record.id, cause, by).await? } else { None };
        if apps == 0 && !told {
            let (what, why) = drained_in_words(&record.id, apps, &leaving);
            self.log(by, what, why).await?;
        }
        Ok(Drained { server: record.id, apps, moving, leaving })
    }

    /// `server` drains from now on, and `first` is booked off it if it may be: told by the one entry, of the app that
    /// moves first or, where none does yet, of the drain, with what leaves it besides. `None` when it stood active no
    /// more, or is the last that does and `keep_one`.
    async fn begin(
        &self,
        server: &ServerId,
        keep_one: bool,
        first: Option<&Move>,
        (apps, leaving): (usize, &[String]),
        by: &str,
    ) -> Result<Option<Stepped>, MoveError> {
        let moving = match first {
            Some(first) => Some(self.booked_in_words(first).await?),
            None => None,
        };
        let says = |stepped: &Stepped| match &moving {
            Some((what, why)) if stepped.booked => (what.clone(), and_leaving(why, leaving)),
            _ => drained_in_words(server, apps, leaving),
        };
        let drain = PoolStep::Drain { server, keep_one_active: keep_one, first };
        Ok(self.take(drain, by, says).await?.map(|(stepped, _)| stepped))
    }

    /// Books the move of the next app off draining `from`, unless it leaves or takes another now. An app that fits
    /// nowhere, or that a custom domain pins on the autoscaler's drain, stops the drain: `from` takes apps again,
    /// and the activity log says why.
    pub async fn next(&self, from: &ServerId, cause: MoveCause, by: &str) -> Result<Option<Move>, MoveError> {
        let booking = match self.next_off(from, cause).await {
            Ok(Some(booking)) => booking,
            Ok(None) => return Ok(None),
            Err(refused @ (MoveError::FitsNowhere { .. } | MoveError::Pinned { .. })) => {
                let says =
                    saying(format!("stopped draining {from}"), format!("{refused}, and takes apps again"));
                self.take(takes_apps_again(from), by, says).await?;
                return Err(refused);
            }
            Err(other) => return Err(other),
        };
        let (what, why) = self.booked_in_words(&booking).await?;
        let booked = self.take(PoolStep::Book(&booking), by, saying(what, why)).await?;
        Ok(booked.map(|_| booking))
    }

    /// The move of the next app placed on `from` that is not moving, to be booked; `None` while `from` leaves or takes
    /// another app, or runs none.
    async fn next_off(&self, from: &ServerId, cause: MoveCause) -> Result<Option<Move>, MoveError> {
        let moving = self.servers.moving().await?;
        if busy(from, &moving) {
            return Ok(None);
        }
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        let in_flight = |p: &&_| moving.iter().any(|m| m.phase.in_flight() && m.of(p));
        let Some(next) = placements.iter().filter(|p| &p.server == from).find(|p| !in_flight(p)).cloned()
        else {
            return Ok(None);
        };
        if cause == MoveCause::Autoscaler && next.environment == EnvTarget::Production {
            let its = std::slice::from_ref(&next.project);
            let pinned = pinned_productions(self.domains, its, self.published).await?;
            if let Some(domain) = pinned.get(&next.project).and_then(|domains| domains.first()) {
                let app = self.app(&next.project, next.environment).await?;
                return Err(MoveError::Pinned { server: from.to_string(), app, domain: domain.to_string() });
            }
        }
        let records = self.servers.list(self.team).await?;
        let room = with_bookings(capacities(&records, &placements, None, self.clock.now()), &moving);
        // No move takes an app onto a server that runs a spread of it, which the store refuses (decision 0178).
        let spread_on = |id: &ServerId| {
            next.environment == EnvTarget::Production
                && spreads.iter().any(|s| s.project == next.project && &s.server == id)
        };
        let room: Vec<_> = with_spreads(room, &spreads)
            .into_iter()
            .filter(|c| &c.id != from && !busy(&c.id, &moving) && !spread_on(&c.id))
            .collect();
        let need = Need { memory_mb: next.memory_mb, ..Need::for_environment(next.environment) };
        match place(&need, &room) {
            Ok(to) => self.booking(next, to, cause).map(Some),
            Err(why) => Err(MoveError::FitsNowhere {
                server: from.to_string(),
                app: self.app(&next.project, next.environment).await?,
                why: why.to_string(),
            }),
        }
    }

    /// One turn of the loop over the team's moves: each that never switched in time, or whose target stopped
    /// calling in, is cancelled; the names' move is recorded once seen (`names_published`: whether Weft publishes
    /// names at all; if not, the window runs from the switch, or from the start where this loop first sees the move
    /// started); each whose window has passed ends; each leaving spread is taken a step on (`step_spreads`); and each
    /// draining server leaving no app now books its next. Whether it changed where an app runs or is going: a move
    /// cancelled, ended or booked, a spread gone, or a drain stopped.
    pub async fn step(&self, names_published: bool) -> Result<bool, MoveError> {
        let now = self.clock.now();
        let mut changed = false;
        let records = self.servers.list(self.team).await?;
        for moving in self.servers.moving().await?.iter().filter(|m| &m.team == self.team) {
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
            } else if matches!(moving.phase, MovePhase::Switched | MovePhase::Started)
                && moving.names_at.is_none()
                && !names_published
            {
                self.servers.names_moved(&moving.id, moving.changed_at).await?;
            } else if moving.window_over(now) {
                let app = self.app(&moving.project, moving.environment).await?;
                let what = format!("moved {app} from {} to {}", moving.from, moving.to);
                let says = saying(what, "it runs there, and the names point there".to_owned());
                let end = PoolStep::Advance { id: &moving.id, event: MoveEvent::End, now };
                changed |= self.take(end, moving.cause.as_str(), says).await?.is_some();
            }
        }
        changed |= self.step_spreads(names_published, &records, now).await?;
        // Read again: a move cancelled above stopped its drain, and books nothing more.
        let records = self.servers.list(self.team).await?;
        for draining in records.iter().filter(|r| r.standing == Standing::Draining) {
            changed |= self.drain_on(&draining.id).await?;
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
        let (from_target, event) = match &step {
            MoveStep::Staged => (true, MoveEvent::Stage),
            MoveStep::Stopped => (false, MoveEvent::Switch),
            MoveStep::Running => (true, MoveEvent::Start),
            MoveStep::Failed(_) => (true, MoveEvent::Cancel),
        };
        if server != if from_target { &moving.to } else { &moving.from } {
            return Ok(false);
        }
        if let MoveStep::Failed(why) = &step {
            return self.cancel(&moving, &format!("{} could not stage its build: {why}", moving.to)).await;
        }
        // ast-grep-ignore: pool-changed-untold (staged, stopped or running, as its agent says: a failure went above)
        Ok(self.servers.advance(id, event, self.clock.now(), None).await?)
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
        let moving = self.servers.moving().await?;
        let arriving = moving.into_iter().find(|m| {
            m.phase.holds_room() && &m.to == server && &m.project == project && apps.contains(&m.environment)
        });
        let Some(arriving) = arriving else { return Ok(false) };
        self.report(server, &arriving.id, MoveStep::Failed(why.to_owned())).await
    }

    /// Cancels `moving`, which stops the drain it was part of, if any, as an app that fits nowhere does: the server it
    /// was leaving runs it again and takes apps again. Draining it again tries once more.
    pub(crate) async fn cancel(&self, moving: &Move, why: &str) -> Result<bool, MoveError> {
        let app = self.app(&moving.project, moving.environment).await?;
        let what = format!("stopped moving {app} to {}: it stays on {}", moving.to, moving.from);
        // A move off a busy server (decision 0093) left it taking apps: only a drain's stops.
        let says = |stepped: &Stepped| match stepped.takes_apps_again {
            true => (what.clone(), format!("{why}; {} takes apps again", moving.from)),
            false => (what.clone(), why.to_owned()),
        };
        let (now, undrain) = (self.clock.now(), Some(&moving.from));
        let cancel = PoolStep::Cancel { id: &moving.id, now, why: Some(why), undrain };
        Ok(self.take(cancel, moving.cause.as_str(), says).await?.is_some())
    }

    /// Who began the drain of `server`: the newest move booked off it, over or not, since a drain books its first
    /// move as it begins; a person, if none was.
    pub(crate) async fn cause_of(&self, server: &ServerId) -> Result<MoveCause, MoveError> {
        Ok(self.servers.moves_off(server).await?.first().map_or(MoveCause::Drain, |m| m.cause))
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

    /// An app in a person's words: `shop's production`, `shop's previews`.
    pub(crate) async fn app(
        &self,
        project: &weft_domain::ProjectId,
        environment: EnvTarget,
    ) -> Result<String, MoveError> {
        Ok(in_words(&self.projects.list(self.team).await?, project, environment))
    }

    /// An entry for what changed nothing.
    async fn log(&self, by: &str, what: String, why: String) -> Result<(), MoveError> {
        let entry = Activity {
            team: self.team.clone(),
            at: self.clock.now(),
            by: by.to_owned(),
            what,
            why,
            done: true,
        };
        // ast-grep-ignore: entry-written-apart (a drain asked for again: nothing changed)
        Ok(self.activity.record(entry).await?)
    }
}

/// A draining `server` stands active again.
pub(crate) const fn takes_apps_again(server: &ServerId) -> PoolStep<'_> {
    PoolStep::Stand { server, from: Standing::Draining, to: Standing::Active, keep_one_active: false }
}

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
