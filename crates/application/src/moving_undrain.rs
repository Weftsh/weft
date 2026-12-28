//! A drain's next move, booked once the last has left; and a person stopping a drain (decision 0071, `Undrain` in
//! `specs/tla/Moves.tla`): the server takes apps again. The move under way off it goes on to its end, since its app may
//! already be stopped there, and nothing more is booked off it; the apps already moved stay moved.

use weft_domain::{Move, ServerId, Standing};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DomainStore, Ids, MoveStore, ProjectStore, ServerStore,
    SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::moving::{MoveError, Moving};
use crate::only_builds::BuildsKept;

/// What stopping a drain did: whether the server was draining, and the move off it still under way, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undrained {
    pub server: ServerId,
    pub was_draining: bool,
    pub moving: Option<Move>,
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
    /// `by` stops the drain of `server`: it takes apps again. A server that is not draining is left as it is.
    pub async fn undrain(&self, server: &str, by: &str) -> Result<Undrained, MoveError> {
        let record = self.record(server).await?;
        let moving = self.servers.moving_in(self.team).await?;
        let moving = moving.into_iter().find(|m| m.from == record.id && m.phase.under_way());
        let mut was_draining = record.standing == Standing::Draining;
        if was_draining {
            let mut why = "it takes apps again, and the apps already moved stay moved".to_owned();
            if let Some(moving) = &moving {
                let app = self.app(&moving.project, moving.environment).await?;
                why.push_str(&format!("; {app} still moves to {}, as it had begun to", moving.to));
            }
            let word = self.word(by, format!("stopped draining {}", record.id), why);
            let (is, to) = (Standing::Draining, Standing::Active);
            was_draining =
                self.servers.stand_telling(self.activity, &record.id, is, to, false, &word).await?;
        }
        Ok(Undrained { server: record.id, was_draining, moving })
    }

    /// Books the next move off the draining `server`, if none is under way. Whether it did, or stopped the drain. While
    /// the bucket does not hold the next app's build yet, or cannot be asked, or which build that is does not read back,
    /// the drain waits.
    pub(crate) async fn drain_on<R: DeploymentStore + ?Sized>(
        &self,
        server: &ServerId,
        builds: &BuildsKept<'_, R>,
    ) -> Result<bool, MoveError> {
        let cause = self.cause_of(server).await?;
        match self.next(server, cause, cause.as_str(), builds).await {
            Err(stopped) if stopped.stops_a_drain() => Ok(true),
            Err(waits) if waits.holds_up_a_drain() => Ok(false),
            booked => booked.map(|next| next.is_some()),
        }
    }
}
