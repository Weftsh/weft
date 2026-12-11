//! A person stops a drain (decision 0071, `Undrain` in `specs/tla/Moves.tla`): the server takes apps again. The move
//! under way off it goes on to its end, since its app may already be stopped there, and nothing more is booked off it;
//! the apps already moved stay moved.

use weft_domain::{Move, ServerId, Standing};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::moving::{MoveError, Moving};

/// What stopping a drain did: whether the server was draining, and the move off it still under way, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undrained {
    pub server: ServerId,
    pub was_draining: bool,
    pub moving: Option<Move>,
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
    /// `by` stops the drain of `server`: it takes apps again. A server that is not draining is left as it is.
    pub async fn undrain(&self, server: &str, by: &str) -> Result<Undrained, MoveError> {
        let record = self.record(server).await?;
        let moving = self.servers.moving().await?;
        let moving = moving.into_iter().find(|m| m.from == record.id && m.phase.under_way());
        let was_draining = record.standing == Standing::Draining
            && self.servers.stand(&record.id, Standing::Draining, Standing::Active, false).await?;
        if was_draining {
            let mut why = "it takes apps again, and the apps already moved stay moved".to_owned();
            if let Some(moving) = &moving {
                let app = self.app(&moving.project, moving.environment).await?;
                why.push_str(&format!("; {app} still moves to {}, as it had begun to", moving.to));
            }
            self.log(by, format!("stopped draining {}", record.id), why).await?;
        }
        Ok(Undrained { server: record.id, was_draining, moving })
    }
}
