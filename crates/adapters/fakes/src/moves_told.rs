//! A move's step in memory, with the word that tells of it or without: the word written in the activity log under its
//! lock while the moves are held, so that both are made or neither (`specs/tla/StepTold.tla`).

use std::sync::atomic::Ordering;

use weft_domain::{MoveEvent, MoveId, Timestamp, without_nul};
use weft_ports::{ServerStoreError, TellsOfMoves, Word};

use crate::{MemoryActivity, MemoryServers, lock};

impl MemoryServers {
    /// `MoveStore::advance`, with `told` in the same step. The word is written once the step is sure to take and before
    /// anything of it is changed: one that cannot be written leaves all as it was.
    pub(super) fn step(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id) else { return Ok(false) };
        let Some(next) =
            moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail))
        else {
            return Ok(false);
        };
        let mut leaves = placements.values_mut().find(|p| moving.of(p) && p.server == moving.from);
        if event == MoveEvent::Switch && leaves.is_none() {
            return Ok(false);
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        if let Some(placement) = leaves.as_mut().filter(|_| event == MoveEvent::Switch) {
            let takes_memory = servers.get(&moving.to).is_some_and(|server| server.takes_memory);
            self.land(placement, (&moving.to, takes_memory), moving.memory_mb, now);
        }
        moving.phase = next;
        moving.changed_at = now;
        if event == MoveEvent::Cancel {
            moving.why = why.map(without_nul);
        }
        Ok(true)
    }

    /// `MoveStore::lead`, with `told` in the same step, as `step` writes it.
    pub(super) fn led(
        &self,
        id: &MoveId,
        at: Timestamp,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        if self.14.load(Ordering::SeqCst) {
            return Err(ServerStoreError::Unavailable("it does not answer".to_owned()));
        }
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.waits_to_be_led()) else { return Ok(false) };
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        moving.led_at = Some(at);
        Ok(true)
    }
}

impl TellsOfMoves<MemoryActivity> for MemoryServers {
    async fn advance_telling(
        &self,
        activity: &MemoryActivity,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.step(id, event, now, why, Some((activity, word)))
    }

    async fn lead_telling(
        &self,
        activity: &MemoryActivity,
        id: &MoveId,
        at: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.led(id, at, Some((activity, word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_moves_contract!(((MemoryServers::default(), MemoryActivity::default()), ()));
}
