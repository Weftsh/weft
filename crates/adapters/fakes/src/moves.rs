//! The moves of apps between servers, kept beside the placements in `MemoryServers` and changed by the pool's steps
//! (`crate::pool`).

use std::collections::BTreeMap;

use weft_domain::{Move, MoveEvent, MoveId, Placement, ServerId, TeamId, Timestamp};
use weft_ports::{MoveStore, PoolStep, ServerStoreError};

use crate::lock;
use crate::servers::MemoryServers;

/// The moves in flight that `ours` takes, oldest booking first.
fn in_flight(moves: &BTreeMap<MoveId, Move>, ours: impl Fn(&Move) -> bool) -> Vec<Move> {
    let mut moving: Vec<Move> = moves.values().filter(|m| m.phase.in_flight() && ours(m)).cloned().collect();
    moving.sort_by(|a, b| a.booked_at.cmp(&b.booked_at).then_with(|| a.id.cmp(&b.id)));
    moving
}

impl MoveStore for MemoryServers {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        Ok(self.untold(PoolStep::Book(&booking))?.is_some())
    }

    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        let step = match event {
            MoveEvent::Cancel => PoolStep::Cancel { id, now, why, undrain: None },
            event => PoolStep::Advance { id, event, now },
        };
        Ok(self.untold(step)?.is_some())
    }

    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.names_at.is_none()) else { return Ok(false) };
        moving.names_at = Some(at);
        Ok(true)
    }

    async fn moving(&self) -> Result<Vec<Move>, ServerStoreError> {
        self.9.one_more();
        Ok(in_flight(&lock(&self.3), |_| true))
    }

    async fn moving_in(&self, team: &TeamId) -> Result<Vec<Move>, ServerStoreError> {
        Ok(in_flight(&lock(&self.3), |moving| &moving.team == team))
    }

    async fn find_move(&self, id: &MoveId) -> Result<Option<Move>, ServerStoreError> {
        Ok(lock(&self.3).get(id).cloned())
    }

    async fn moves_off(&self, server: &ServerId) -> Result<Vec<Move>, ServerStoreError> {
        let mut off: Vec<Move> = lock(&self.3).values().filter(|m| &m.from == server).cloned().collect();
        off.sort_by(|a, b| b.booked_at.cmp(&a.booked_at).then_with(|| b.id.cmp(&a.id)));
        Ok(off)
    }

    async fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        Ok(self.untold(PoolStep::FailOver { app, to, cutoff, now, why })?.is_some())
    }
}
