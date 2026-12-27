//! The moves of apps between servers, kept beside the placements in `MemoryServers` and changed under the same
//! locks, servers first, then placements, then moves, then spreads, then who has the say, as one transaction would.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::moves::busy;
use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Need, Placement, ProjectId, ServerId,
    SpreadPhase, Standing, TeamId, Timestamp, without_nul,
};
use weft_ports::{MoveStore, ServerStoreError};

use crate::lock;
use crate::room::{fits, taken};
use crate::servers::MemoryServers;

/// The moves in flight that `ours` takes, oldest booking first.
fn in_flight(moves: &BTreeMap<MoveId, Move>, ours: impl Fn(&Move) -> bool) -> Vec<Move> {
    let mut moving: Vec<Move> = moves.values().filter(|m| m.phase.in_flight() && ours(m)).cloned().collect();
    moving.sort_by(|a, b| a.booked_at.cmp(&b.booked_at).then_with(|| a.id.cmp(&b.id)));
    moving
}

impl MemoryServers {
    /// Books `booking` if it may be; one of a drain (`drained`) only while the server it leaves drains for its cause or for
    /// nobody recorded, and one that evens servers out only while the pool is as `seen` when it was decided.
    fn book_if(&self, booking: Move, drained: bool, seen: Option<&EvenSeen>) -> bool {
        self.about_to_book();
        let deleted = lock(&self.12);
        if deleted.contains(&booking.project) {
            return false;
        }
        let servers = lock(&self.0);
        let placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let spreads = lock(&self.7);
        let placed = placements.values().find(|p| booking.of(p) && p.server == booking.from);
        let Some(set_aside) = placed.map(|p| p.memory_mb) else { return false };
        let spread_there = booking.environment == EnvTarget::Production
            && spreads.contains_key(&(booking.project.clone(), booking.to.clone()));
        let label = Need::for_environment(booking.environment).label;
        let target_takes_it = servers.get(&booking.to).is_some_and(|s| {
            let taken = taken(&s.id, &placements, &moves, &spreads);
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
            || (drained && !drains_for)
        {
            return false;
        }
        if let Some(seen) = seen {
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
                        && taken(&seen.id, &placements, &moves, &spreads) == seen.memory_reserved_mb
                })
            });
            if in_the_way || !same {
                return false;
            }
        }
        moves.insert(booking.id.clone(), Move { phase: MovePhase::Booked, ..booking });
        true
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
}

impl MoveStore for MemoryServers {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        Ok(self.book_if(booking, false, None))
    }

    async fn book_drain(&self, booking: Move) -> Result<bool, ServerStoreError> {
        Ok(self.book_if(booking, true, None))
    }

    async fn book_even(&self, booking: Move, seen: &EvenSeen) -> Result<bool, ServerStoreError> {
        Ok(self.book_if(booking, false, Some(seen)))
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
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id) else { return Ok(false) };
        let Some(next) =
            moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail))
        else {
            return Ok(false);
        };
        if event == MoveEvent::Switch {
            let Some(placement) = placements.values_mut().find(|p| moving.of(p) && p.server == moving.from)
            else {
                return Ok(false);
            };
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

    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.names_at.is_none()) else { return Ok(false) };
        moving.names_at = Some(at);
        Ok(true)
    }

    async fn lead(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        if self.14.load(Ordering::SeqCst) {
            return Err(ServerStoreError::Unavailable("it does not answer".to_owned()));
        }
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.waits_to_be_led()) else { return Ok(false) };
        moving.led_at = Some(at);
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

    async fn drained_by(&self, server: &ServerId) -> Result<Option<MoveCause>, ServerStoreError> {
        let servers = lock(&self.0);
        let drains = servers.get(server).is_some_and(|s| s.standing == Standing::Draining);
        Ok(lock(&self.22).get(server).copied().filter(|_| drains))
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
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let mut spreads = lock(&self.7);
        let failed =
            servers.get(&app.server).filter(|s| s.standing != Standing::Retired && s.last_seen <= cutoff);
        let target = servers.get(to).filter(|s| s.standing == Standing::Active && s.last_seen > cutoff);
        let (Some(failed), Some(target)) = (failed, target) else { return Ok(false) };
        let own = (app.environment == EnvTarget::Production).then(|| (app.project.clone(), to.clone()));
        let spread_there = own.as_ref().and_then(|own| spreads.get(own)).map(|s| s.phase);
        if spread_there.is_some_and(|phase| phase != SpreadPhase::Serving) {
            return Ok(false);
        }
        // The spread that becomes its home holds the app's memory there already.
        let its = own.as_ref().and_then(|own| spreads.get(own)).map_or(0, |s| s.memory_mb);
        let held = taken(to, &placements, &moves, &spreads).saturating_sub(its);
        let moving = moves.values().any(|m| m.phase.holds_room() && m.of(app));
        let Some(placement) = placements.values_mut().find(|p| {
            let same = p.project == app.project && p.environment == app.environment;
            same && p.server == app.server && p.memory_mb == app.memory_mb
        }) else {
            return Ok(false);
        };
        if target.team != failed.team || moving || !fits(target, held, memory_mb) {
            return Ok(false);
        }
        self.land(placement, (to, target.takes_memory), memory_mb, now);
        if let Some(own) = own {
            spreads.remove(&own);
        }
        let caught = moves.values_mut().filter(|m| m.of(app) && m.to == app.server);
        for (ended, next) in caught.filter_map(|m| m.phase.after(MoveEvent::Fail).map(|next| (m, next))) {
            ended.phase = next;
            ended.changed_at = now;
            ended.why = Some(why.to_owned());
        }
        Ok(true)
    }
}
