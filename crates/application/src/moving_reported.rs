//! What an agent says of the moves its server takes part in (`Moving::report`): with every claim, and with every renewal
//! of a job's lease, how far each of them is, said again until its routing table moves on (decision 0071).

use weft_domain::{Move, MoveEvent, MoveId, ServerId};
use weft_ports::{
    ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore, TellsOfMoves,
    TellsOfServers,
};

use crate::moving::{MoveError, MoveStep, Moving};

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Takes all that `server`'s agent says in one call, as `report` takes each, and whether any of it moved a move on.
    /// The team's moves in flight are read once for all of it, and only a step that this reading lets through asks more
    /// of the store: nearly every one was taken long ago. A move that is over is not among them, and takes no step.
    pub async fn reported(&self, server: &ServerId, said: &[(MoveId, MoveStep)]) -> Result<bool, MoveError> {
        if said.is_empty() {
            return Ok(false);
        }
        let in_flight = self.servers.moving_in(self.team).await?;
        let mut moved = false;
        for (id, step) in said {
            if let Some(moving) = in_flight.iter().find(|moving| &moving.id == id) {
                moved |= self.take_step(moving, server, step).await?;
            }
        }
        Ok(moved)
    }

    /// Takes `step` of `moving`, as it was read, if it is `server`'s to say and that phase lets it through. The reading
    /// only leaves out: the store takes the step by the phase it finds under its lock (`Switch` in `specs/tla/Moves.tla`).
    pub(crate) async fn take_step(
        &self,
        moving: &Move,
        server: &ServerId,
        step: &MoveStep,
    ) -> Result<bool, MoveError> {
        let (sayer, event) = match step {
            MoveStep::Staged => (&moving.to, MoveEvent::Stage),
            MoveStep::Stopped => (&moving.from, MoveEvent::Switch),
            MoveStep::Running => (&moving.to, MoveEvent::Start),
            MoveStep::Failed(_) => (&moving.to, MoveEvent::Cancel),
        };
        if server != sayer || moving.phase.after(event).is_none() {
            return Ok(false);
        }
        if let MoveStep::Failed(why) = step {
            return self.cancel(moving, &format!("{} could not stage its build: {why}", moving.to)).await;
        }
        Ok(self.servers.advance(&moving.id, event, self.clock.now(), None).await?)
    }
}
