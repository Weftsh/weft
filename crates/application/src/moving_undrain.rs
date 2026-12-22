//! A drain's next move, booked once the last has left; and a person stopping a drain (decision 0071, `Undrain` in
//! `specs/tla/Moves.tla`): the server takes apps again. The move under way off it goes on to its end, since its app may
//! already be stopped there, and nothing more is booked off it; the apps already moved stay moved.

use weft_domain::{Move, ServerId, Standing};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, ProjectStore, TellsOfThePool};

use crate::moving::{MoveError, Moving, takes_apps_again};
use crate::moving_steps::saying;

/// What stopping a drain did: whether the server was draining, and the move off it still under way, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undrained {
    pub server: ServerId,
    pub was_draining: bool,
    pub moving: Option<Move>,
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
    /// `by` stops the drain of `server`: it takes apps again. A server that is not draining is left as it is.
    pub async fn undrain(&self, server: &str, by: &str) -> Result<Undrained, MoveError> {
        let record = self.record(server).await?;
        let moving = self.servers.moving().await?;
        let moving = moving.into_iter().find(|m| m.from == record.id && m.phase.under_way());
        if record.standing != Standing::Draining {
            return Ok(Undrained { server: record.id, was_draining: false, moving });
        }
        let mut why = "it takes apps again, and the apps already moved stay moved".to_owned();
        if let Some(moving) = &moving {
            let app = self.app(&moving.project, moving.environment).await?;
            why.push_str(&format!("; {app} still moves to {}, as it had begun to", moving.to));
        }
        let says = saying(format!("stopped draining {}", record.id), why);
        let stood = self.take(takes_apps_again(&record.id), by, says).await?;
        Ok(Undrained { server: record.id, was_draining: stood.is_some(), moving })
    }

    /// Books the next move off the draining `server`, if none is under way. Whether it did, or stopped the drain.
    pub(crate) async fn drain_on(&self, server: &ServerId) -> Result<bool, MoveError> {
        let cause = self.cause_of(server).await?;
        let booked = self.next(server, cause, cause.as_str()).await;
        let stopped = matches!(booked, Err(MoveError::FitsNowhere { .. } | MoveError::Pinned { .. }));
        if stopped { Ok(true) } else { booked.map(|next| next.is_some()) }
    }
}
