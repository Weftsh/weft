//! The autoscaler moves one app off a busy server to a quiet one (decision 0093), as a drain moves its apps (decision
//! 0071): booked by compare-and-set, then staged, handed over and switched as the agents report. The server it leaves
//! keeps taking apps; nothing more is booked off it. One app off a full server onto an emptier one, to even them out
//! (decision 0246), goes the same way, but is booked only while the pool is as it was when that was decided.

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{Activity, EnvTarget, Move, MoveCause, MoveId, MovePhase, Need, ProjectId, ServerId};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DomainStore, Ids, MoveStore, OnlyWhile, ProjectStore, ServerStore,
    SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::moving::{MoveError, Moving, going};
use crate::only_builds::{BuildsKept, InBucket};

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Books the move of `project`'s `environment` from `from` to `to`, unless it is no longer placed on `from`, `to`
    /// no longer stands active, is labelled for it or gives it as much memory as it has, or either server or the app
    /// is moving already: the store checks each under its lock, as the model's re-check when a decision is applied.
    /// The booked move, if it was, and the entry that says so because of `why`, written in the same step.
    pub async fn relieve<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        to: &ServerId,
        project: &ProjectId,
        environment: EnvTarget,
        builds: &BuildsKept<'_, R>,
        why: &str,
    ) -> Result<Option<(Move, Activity)>, MoveError> {
        let Some(booking) = self.off(from, to, project, environment, builds).await? else { return Ok(None) };
        self.books(booking, OnlyWhile::Allowed, why).await
    }

    /// Books the same move to even the two servers out, unless anything `relieve` asks has changed, or anything else of the
    /// pool as it was `seen`: the store checks all of it in one step (`specs/tla/Autoscaler.tla`).
    pub async fn even<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        to: &ServerId,
        (project, environment): (&ProjectId, EnvTarget),
        seen: &EvenSeen,
        builds: &BuildsKept<'_, R>,
        why: &str,
    ) -> Result<Option<(Move, Activity)>, MoveError> {
        let Some(booking) = self.off(from, to, project, environment, builds).await? else { return Ok(None) };
        self.books(booking, OnlyWhile::Seen(seen), why).await
    }

    /// Books `booking`, `only` while that holds too: it, and its entry, if the store took it.
    async fn books(
        &self,
        booking: Move,
        only: OnlyWhile<'_>,
        why: &str,
    ) -> Result<Option<(Move, Activity)>, MoveError> {
        let app = self.app(&booking.project, booking.environment).await?;
        let word = self.word(booking.cause.as_str(), going(&app, &booking), why.to_owned());
        Ok(self.book_telling(&booking, only, &word).await?.then_some((booking, word.entry)))
    }

    /// The autoscaler's move of `project`'s `environment` off `from`, to book; `None` if it is placed there no longer, or
    /// has its only build there, or may have, which `to` could not get.
    async fn off<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        to: &ServerId,
        project: &ProjectId,
        environment: EnvTarget,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Option<Move>, MoveError> {
        let placements = self.servers.placements_of(std::slice::from_ref(project)).await?;
        let placed = placements.iter().find(|p| p.environment == environment);
        let Some(placement) = placed.filter(|p| &p.server == from) else { return Ok(None) };
        if builds.elsewhere(project, environment).await? != InBucket::Held {
            return Ok(None);
        }
        let need = Need::running_with(environment, placement.memory_mb);
        let records = self.servers.list(self.team).await?;
        let takes_memory = records.iter().any(|r| &r.id == to && r.takes_memory);
        let now = self.clock.now();
        let id = MoveId::parse(&self.ids.next("mov")).map_err(|e| MoveError::Unavailable(e.to_string()))?;
        Ok(Some(Move {
            id,
            team: self.team.clone(),
            project: project.clone(),
            environment,
            from: from.clone(),
            to: to.clone(),
            memory_mb: need.memory_by_agent(takes_memory),
            phase: MovePhase::Booked,
            cause: MoveCause::Autoscaler,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        }))
    }
}
