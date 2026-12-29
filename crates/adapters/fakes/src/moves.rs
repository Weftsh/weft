//! The moves of apps between servers, kept beside the placements in `MemoryServers` and changed under the same
//! locks, servers first, then placements, then moves, then spreads, then who has the say, as one transaction would.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::moves::busy;
use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Need, Placement, ProjectId, ServerId, Standing,
    TeamId, Timestamp,
};
use weft_ports::{FailedApp, MoveStore, OnlyWhile, ServerStoreError, Word};

use crate::room::{fits, taken};
use crate::servers::MemoryServers;
use crate::{MemoryActivity, lock};

#[path = "moves_told.rs"]
mod told;

/// The moves in flight that `ours` takes, oldest booking first.
fn in_flight(moves: &BTreeMap<MoveId, Move>, ours: impl Fn(&Move) -> bool) -> Vec<Move> {
    let mut moving: Vec<Move> = moves.values().filter(|m| m.phase.in_flight() && ours(m)).cloned().collect();
    moving.sort_by(|a, b| a.booked_at.cmp(&b.booked_at).then_with(|| a.id.cmp(&b.id)));
    moving
}

impl MemoryServers {
    /// Books `booking` if it may be, and `only` while that holds too, with `told` in the same step, as `step` writes it.
    fn book_if(
        &self,
        booking: Move,
        only: OnlyWhile<'_>,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        self.about_to_book();
        let deleted = lock(&self.12);
        if deleted.contains(&booking.project) {
            return Ok(false);
        }
        let servers = lock(&self.0);
        let placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let (spreads, services) = (lock(&self.7), lock(&self.25));
        let placed = placements.values().find(|p| booking.of(p) && p.server == booking.from);
        let Some(set_aside) = placed.map(|p| p.memory_mb) else { return Ok(false) };
        let spread_there = booking.environment == EnvTarget::Production
            && spreads.contains_key(&(booking.project.clone(), booking.to.clone()));
        let label = Need::for_environment(booking.environment).label;
        let target_takes_it = servers.get(&booking.to).is_some_and(|s| {
            let taken = taken(&s.id, &placements, &moves, &spreads, &services);
            s.standing == Standing::Active
                && s.team == booking.team
                && s.labels.contains(&label)
                && fits(s, taken, booking.memory_mb)
                && booking.holds_what_it_needs(set_aside, s.takes_memory)
        });
        let moving: Vec<Move> = moves.values().cloned().collect();
        let app_moving = moving.iter().any(|m| {
            m.phase.in_flight() && m.project == booking.project && m.environment == booking.environment
        });
        let drains_for = servers.get(&booking.from).is_some_and(|s| s.standing == Standing::Draining)
            && lock(&self.22).get(&booking.from).is_none_or(|by| *by == booking.cause);
        if spread_there
            || !target_takes_it
            || app_moving
            || busy(&booking.from, &moving)
            || busy(&booking.to, &moving)
            || moves.contains_key(&booking.id)
            || (matches!(only, OnlyWhile::Drained) && !drains_for)
        {
            return Ok(false);
        }
        if let OnlyWhile::Seen(seen) = only {
            let in_the_way = moving.iter().filter(|m| m.team == booking.team).any(|m| {
                let its = m.project == booking.project && m.environment == booking.environment;
                m.phase.under_way() || (its && m.changed_at > seen.rested_since)
            });
            let production = Need::for_environment(EnvTarget::Production).label;
            let same = seen.servers.iter().all(|seen| {
                servers.get(&seen.id).is_some_and(|s| {
                    s.team == booking.team
                        && s.standing == Standing::Active
                        && s.memory_mb == seen.memory_total_mb
                        && s.labels.contains(&production) == seen.takes_productions
                        && taken(&seen.id, &placements, &moves, &spreads, &services)
                            == seen.memory_reserved_mb
                })
            });
            if in_the_way || !same {
                return Ok(false);
            }
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        moves.insert(booking.id.clone(), Move { phase: MovePhase::Booked, ..booking });
        Ok(true)
    }
}

impl MemoryServers {
    /// Places the app of `placement` on `to`, whose agent `takes_memory` figures or does not, with `memory_mb` set aside.
    /// What the deploy with the say has then, if one has it, is `Say::landed`'s to say.
    fn land(
        &self,
        placement: &mut Placement,
        (to, takes_memory): (&ServerId, bool),
        memory_mb: u64,
        now: Timestamp,
    ) {
        let key = (placement.project.clone(), placement.environment.as_str());
        if let Some(app) = lock(&self.18).get_mut(&key) {
            app.say = app.say.clone().landed(placement.memory_mb, memory_mb, takes_memory);
        }
        placement.server = to.clone();
        placement.memory_mb = memory_mb;
        placement.placed_at = now;
    }

    /// Makes every later `lead` fail (`true`), or work again (`false`).
    pub fn fail_leads(&self, failing: bool) {
        self.14.store(failing, Ordering::SeqCst);
    }

    /// Has a move or a spread that no release here can read hold `server`, as a later one leaves behind when an operator
    /// goes back. The fake keeps no such row: only `unread_on` and `end_unread` see it.
    pub fn left_unread(&self, server: &ServerId) {
        *lock(&self.24).entry(server.clone()).or_default() += 1;
    }
}

impl MoveStore for MemoryServers {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        self.book_if(booking, OnlyWhile::Allowed, None)
    }

    async fn book_drain(&self, booking: Move) -> Result<bool, ServerStoreError> {
        self.book_if(booking, OnlyWhile::Drained, None)
    }

    async fn book_even(&self, booking: Move, seen: &EvenSeen) -> Result<bool, ServerStoreError> {
        self.book_if(booking, OnlyWhile::Seen(seen), None)
    }

    async fn last_move(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> Result<Option<Move>, ServerStoreError> {
        self.11.last_moves.one_more();
        let moves = lock(&self.3);
        let its = moves.values().filter(|m| &m.project == project && m.environment == environment);
        Ok(its.max_by(|a, b| a.booked_at.cmp(&b.booked_at).then_with(|| a.id.cmp(&b.id))).cloned())
    }

    async fn cancelled_for_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        since: Timestamp,
    ) -> Result<Vec<Move>, ServerStoreError> {
        let moves = lock(&self.3);
        let its = moves.values().filter(|m| &m.project == project && m.environment == environment);
        let refused = |m: &&Move| m.cause == MoveCause::Memory && m.phase == MovePhase::Cancelled;
        let mut cancelled: Vec<Move> =
            its.filter(refused).filter(|m| m.changed_at >= since).cloned().collect();
        cancelled.sort_by(|a, b| b.changed_at.cmp(&a.changed_at).then_with(|| b.id.cmp(&a.id)));
        Ok(cancelled)
    }

    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        self.step(id, event, now, why, None)
    }

    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.names_at.is_none()) else { return Ok(false) };
        moving.names_at = Some(at);
        Ok(true)
    }

    async fn lead(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.led(id, at, None)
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

    async fn drained_by(&self, server: &ServerId) -> Result<Option<MoveCause>, ServerStoreError> {
        let servers = lock(&self.0);
        let drains = servers.get(server).is_some_and(|s| s.standing == Standing::Draining);
        Ok(lock(&self.22).get(server).copied().filter(|_| drains))
    }

    async fn unread_on(&self, servers: &[ServerId]) -> Result<Vec<ServerId>, ServerStoreError> {
        let unread = lock(&self.24);
        Ok(servers.iter().filter(|server| unread.contains_key(server)).cloned().collect())
    }

    async fn end_unread(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
        _: Timestamp,
        _: &str,
    ) -> Result<u32, ServerStoreError> {
        let servers = lock(&self.0);
        let quiet = servers.get(server).is_some_and(|s| s.last_seen <= cutoff);
        Ok(if quiet { lock(&self.24).remove(server).unwrap_or(0) } else { 0 })
    }

    async fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        memory_mb: u64,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        self.failed_over(FailedApp { app, to, memory_mb, cutoff, now, why }, None)
    }
}
