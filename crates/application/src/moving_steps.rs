//! A step of the team's pool taken with the entry that tells of it (`TellsOfThePool`), and a move as it is booked. What
//! an entry needs is read before its step: once the step is taken, nothing is left that could fail.

use weft_domain::{
    Activity, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId, ServerId, Timestamp,
};
use weft_ports::{
    ActivityStore, Clock, DomainStore, Ids, PoolStep, ProjectStore, Stepped, TellsOfThePool, Word,
};

use crate::moving::{MoveError, Moving};

/// An entry's what and why, whatever its step came to.
pub(crate) fn saying(what: String, why: String) -> impl Fn(&Stepped) -> (String, String) + Send + Sync {
    move |_| (what.clone(), why.clone())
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
    /// Takes `step`, told in `by`'s name with the what and the why that `says` has for what it came to: what it came to
    /// and its entry, or `None` when the store refused the step.
    pub(crate) async fn take(
        &self,
        step: PoolStep<'_>,
        by: &str,
        says: impl Fn(&Stepped) -> (String, String) + Send + Sync,
    ) -> Result<Option<(Stepped, Activity)>, MoveError> {
        let at = self.clock.now();
        let entry = |stepped: &Stepped| {
            let (what, why) = says(stepped);
            Activity { team: self.team.clone(), at, by: by.to_owned(), what, why, done: true }
        };
        let words = |stepped: &Stepped| vec![Word::said(entry(stepped))];
        let stepped = self.servers.step(self.activity, step, &words).await?;
        Ok(stepped.map(|stepped| {
            let entry = entry(&stepped);
            (stepped, entry)
        }))
    }

    /// The move of the app `placement` places to `to`, as it is booked now, for `cause`.
    pub(crate) fn booking(
        &self,
        placement: Placement,
        to: ServerId,
        cause: MoveCause,
    ) -> Result<Move, MoveError> {
        let now: Timestamp = self.clock.now();
        Ok(Move {
            id: MoveId::parse(&self.ids.next("mov")).map_err(|e| MoveError::Unavailable(e.to_string()))?,
            team: self.team.clone(),
            project: placement.project,
            environment: placement.environment,
            from: placement.server,
            to,
            memory_mb: placement.memory_mb,
            phase: MovePhase::Booked,
            cause,
            booked_at: now,
            changed_at: now,
            names_at: None,
            why: None,
        })
    }

    /// The what and the why of `booking`'s entry, for an app a drain moves.
    pub(crate) async fn booked_in_words(&self, booking: &Move) -> Result<(String, String), MoveError> {
        let app = self.app(&booking.project, booking.environment).await?;
        let what = format!("moving {app} from {} to {}", booking.from, booking.to);
        Ok((what, self.why_booked(booking).await?))
    }

    /// Books the move of `project`'s `environment` from busy `from` to quiet `to` (decision 0093), for `why`, unless it
    /// is no longer placed on `from`, `to` no longer stands active, or either server or the app is moving already: the
    /// store checks each under its lock, as the model's re-check when a decision is applied. The server it leaves keeps
    /// taking apps, and nothing more is booked off it. The entry it is told with in `by`'s name, if it was booked.
    pub async fn relieve(
        &self,
        (from, to): (&ServerId, &ServerId),
        (project, environment): (&ProjectId, EnvTarget),
        by: &str,
        why: &str,
    ) -> Result<Option<Activity>, MoveError> {
        let placed = self.servers.placements_of(std::slice::from_ref(project)).await?;
        let placed = placed.into_iter().find(|p| p.environment == environment && &p.server == from);
        let Some(placement) = placed else { return Ok(None) };
        let booking = self.booking(placement, to.clone(), MoveCause::Autoscaler)?;
        let what = format!("moving {} from {from} to {to}", self.app(project, environment).await?);
        let booked = self.take(PoolStep::Book(&booking), by, saying(what, why.to_owned())).await?;
        Ok(booked.map(|(_, entry)| entry))
    }
}
