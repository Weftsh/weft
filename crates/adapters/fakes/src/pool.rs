//! The pool's compare-and-sets in memory (`specs/tla/Placement.tla`, `specs/tla/Moves.tla`, `specs/tla/Spreads.tla`):
//! servers, the placements on them, the moves between them and productions' spreads, held at once, servers first, then
//! placements, then moves, then spreads, as one transaction would.

use std::collections::BTreeMap;

use weft_domain::moves::busy;
use weft_domain::{
    EnvTarget, Held, Move, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ServerId, ServerLabel,
    ServerRecord, Spread, SpreadEvent, SpreadPhase, Standing, TeamId, Timestamp, without_nul,
};
use weft_ports::{PoolStep, ServerStoreError, Stepped, TellsOfThePool, WordsOf};

use crate::{MemoryActivity, MemoryServers, lock};

pub(crate) type Spreads = BTreeMap<(ProjectId, ServerId), Spread>;

/// What the steps are judged against, and change.
struct Pool<'a> {
    servers: &'a mut BTreeMap<ServerId, ServerRecord>,
    placements: &'a mut BTreeMap<(ProjectId, &'static str), Placement>,
    moves: &'a mut BTreeMap<MoveId, Move>,
    spreads: &'a mut Spreads,
}

/// What `done` came to, if it was done.
fn when(done: bool, stepped: Stepped) -> Option<Stepped> {
    done.then_some(stepped)
}

impl Pool<'_> {
    fn step(&mut self, step: PoolStep<'_>) -> Option<Stepped> {
        match step {
            PoolStep::Stand { server, from, to, keep_one_active } => {
                when(self.stand(server, from, to, keep_one_active), Stepped::default())
            }
            PoolStep::Retire { server, drain } => {
                if drain {
                    self.stand(server, Standing::Active, Standing::Draining, false);
                }
                when(self.retire(server), Stepped::default())
            }
            PoolStep::Bury { server, team, now } => when(self.bury(server, team, now), Stepped::default()),
            PoolStep::Drain { server, keep_one_active, first } => {
                if !self.stand(server, Standing::Active, Standing::Draining, keep_one_active) {
                    return None;
                }
                Some(Stepped { booked: first.is_some_and(|first| self.book(first)), ..Stepped::default() })
            }
            PoolStep::Book(booking) => {
                when(self.book(booking), Stepped { booked: true, ..Stepped::default() })
            }
            PoolStep::Advance { id, event, now } => {
                when(self.advance(id, event, now, None), Stepped::default())
            }
            PoolStep::Cancel { id, now, why, undrain } => {
                if !self.advance(id, MoveEvent::Cancel, now, why) {
                    return None;
                }
                let takes_apps_again = undrain
                    .is_some_and(|server| self.stand(server, Standing::Draining, Standing::Active, false));
                Some(Stepped { takes_apps_again, ..Stepped::default() })
            }
            PoolStep::FailOver { app, to, cutoff, now, why } => {
                let caught = self.fail_over(app, to, cutoff, now, why)?;
                Some(Stepped { caught, ..Stepped::default() })
            }
            PoolStep::Spread { spread, cutoff } => when(self.spread(spread, cutoff), Stepped::default()),
            PoolStep::AdvanceSpread { project, server, event } => {
                let still_spread = self.advance_spread(project, server, event)?;
                Some(Stepped { still_spread, ..Stepped::default() })
            }
            PoolStep::DropOn { server, cutoff } => {
                let dropped = self.drop_on(server, cutoff);
                when(!dropped.is_empty(), Stepped { dropped, ..Stepped::default() })
            }
        }
    }

    fn stand(&mut self, server: &ServerId, from: Standing, to: Standing, keep_one_active: bool) -> bool {
        let Some(team) = self.servers.get(server).map(|s| s.team.clone()) else { return false };
        let active = |s: &ServerRecord| s.team == team && s.standing == Standing::Active;
        let others_active = self.servers.values().any(|s| &s.id != server && active(s));
        let Some(record) = self.servers.get_mut(server) else { return false };
        if record.standing != from || (keep_one_active && !others_active) {
            return false;
        }
        record.standing = to;
        if from == Standing::Active && to == Standing::Draining {
            self.drain(server);
        }
        true
    }

    fn retire(&mut self, server: &ServerId) -> bool {
        let runs = self.placements.values().any(|p| &p.server == server)
            || self.spreads.values().any(|s| &s.server == server)
            || self.moves.values().any(|m| m.phase.in_flight() && m.touches(server));
        let draining = |s: &&mut ServerRecord| s.standing == Standing::Draining;
        let Some(record) = self.servers.get_mut(server).filter(draining) else { return false };
        if !runs {
            record.standing = Standing::Retired;
        }
        !runs
    }

    /// Its agent never called: the record was last seen at the epoch, so it reads as offline.
    fn bury(&mut self, server: &ServerId, team: &TeamId, now: Timestamp) -> bool {
        if self.servers.contains_key(server) {
            return false;
        }
        let tombstone = ServerRecord {
            id: server.clone(),
            team: team.clone(),
            agent_version: String::new(),
            first_seen: now,
            last_seen: Timestamp::from_millis(0),
            memory_mb: None,
            cpus: None,
            address: None,
            standing: Standing::Retired,
            labels: ServerLabel::every(),
            updates_itself: false,
            router_down: false,
            edge_ready: false,
            builds_ahead: false,
            plain_processes: false,
            takes_spreads: false,
            router_key: None,
            held: Held::default(),
            offline_since: None,
            bucket_away: None,
            router_version: None,
        };
        self.servers.insert(server.clone(), tombstone);
        true
    }

    /// What a drain does to the spreads on `server`: a starting one ends at once, a serving one leaves.
    fn drain(&mut self, server: &ServerId) {
        self.spreads.retain(|_, s| !(&s.server == server && s.phase == SpreadPhase::Starting));
        let serving = |s: &&mut Spread| &s.server == server && s.phase == SpreadPhase::Serving;
        for spread in self.spreads.values_mut().filter(serving) {
            spread.phase = SpreadPhase::Leaving;
            spread.left_at = None;
        }
    }

    fn book(&mut self, booking: &Move) -> bool {
        let placed_there = self.placements.values().any(|p| booking.of(p) && p.server == booking.from);
        let spread_there = booking.environment == EnvTarget::Production
            && self.spreads.contains_key(&(booking.project.clone(), booking.to.clone()));
        let takes_it = |s: &ServerRecord| s.standing == Standing::Active && s.team == booking.team;
        let target_takes_it = self.servers.get(&booking.to).is_some_and(takes_it);
        let moving: Vec<Move> = self.moves.values().cloned().collect();
        let app_moving = moving.iter().any(|m| {
            m.phase.in_flight() && m.project == booking.project && m.environment == booking.environment
        });
        if !placed_there
            || spread_there
            || !target_takes_it
            || app_moving
            || busy(&booking.from, &moving)
            || busy(&booking.to, &moving)
            || self.moves.contains_key(&booking.id)
        {
            return false;
        }
        self.moves.insert(booking.id.clone(), Move { phase: MovePhase::Booked, ..booking.clone() });
        true
    }

    fn advance(&mut self, id: &MoveId, event: MoveEvent, now: Timestamp, why: Option<&str>) -> bool {
        let Some(moving) = self.moves.get_mut(id) else { return false };
        let next = moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail));
        let Some(next) = next else { return false };
        if event == MoveEvent::Switch {
            let mut placed = self.placements.values_mut();
            let Some(placement) = placed.find(|p| moving.of(p) && p.server == moving.from) else {
                return false;
            };
            placement.server = moving.to.clone();
            placement.placed_at = now;
        }
        moving.phase = next;
        moving.changed_at = now;
        if event == MoveEvent::Cancel {
            moving.why = why.map(without_nul);
        }
        true
    }

    /// The megabytes `server` holds, but for the spread `but`.
    fn held(&self, server: &ServerId, but: Option<&(ProjectId, ServerId)>) -> u64 {
        let placed = self.placements.values().filter(|p| &p.server == server).map(|p| p.memory_mb);
        let booked = self.moves.values().filter(|m| m.phase.holds_room() && &m.to == server);
        let spread = self.spreads.iter().filter(|(key, s)| &s.server == server && Some(*key) != but);
        placed
            .chain(booked.map(|m| m.memory_mb))
            .chain(spread.map(|(_, s)| s.memory_mb))
            .fold(0, u64::saturating_add)
    }

    /// The moves it ended.
    fn fail_over(
        &mut self,
        app: &Placement,
        to: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Option<Vec<Move>> {
        let quiet = |s: &&ServerRecord| s.standing != Standing::Retired && s.last_seen <= cutoff;
        let calling = |s: &&ServerRecord| s.standing == Standing::Active && s.last_seen > cutoff;
        let failed = self.servers.get(&app.server).filter(quiet)?;
        let target = self.servers.get(to).filter(calling)?;
        let own = (app.environment == EnvTarget::Production).then(|| (app.project.clone(), to.clone()));
        let spread_there = own.as_ref().and_then(|own| self.spreads.get(own)).map(|s| s.phase);
        if spread_there.is_some_and(|phase| phase != SpreadPhase::Serving) {
            return None;
        }
        let held = self.held(to, own.as_ref());
        let moving = self.moves.values().any(|m| m.phase.holds_room() && m.of(app));
        let same = |p: &&mut Placement| {
            p.project == app.project && p.environment == app.environment && p.server == app.server
        };
        let placement = self.placements.values_mut().find(same)?;
        let fits = target.memory_mb.is_none_or(|total| held.saturating_add(placement.memory_mb) <= total);
        if target.team != failed.team || moving || !fits {
            return None;
        }
        placement.server = to.clone();
        placement.placed_at = now;
        if let Some(own) = own {
            self.spreads.remove(&own);
        }
        let caught = self.moves.values_mut().filter(|m| m.of(app) && m.to == app.server);
        let ended = caught.filter_map(|m| {
            m.phase = m.phase.after(MoveEvent::Fail)?;
            m.changed_at = now;
            m.why = Some(why.to_owned());
            Some(m.clone())
        });
        Some(ended.collect())
    }

    fn spread(&mut self, spread: &Spread, cutoff: Timestamp) -> bool {
        let production =
            |p: &&Placement| p.project == spread.project && p.environment == EnvTarget::Production;
        let home = self.placements.values().find(production).filter(|home| home.server != spread.server);
        let Some(home) = home else { return false };
        let ours = |id: &ServerId| self.servers.get(id).filter(|s| s.team == spread.team);
        let target = ours(&spread.server).filter(|s| s.standing == Standing::Active && s.last_seen > cutoff);
        let (Some(target), Some(_)) = (target, ours(&home.server)) else { return false };
        let moving: Vec<Move> = self.moves.values().cloned().collect();
        let app_moving = moving.iter().any(|m| m.phase.in_flight() && m.of(home));
        let key = (spread.project.clone(), spread.server.clone());
        if app_moving || busy(&spread.server, &moving) || self.spreads.contains_key(&key) {
            return false;
        }
        let held = self.held(&spread.server, None).saturating_add(home.memory_mb);
        if target.memory_mb.is_some_and(|total| held > total) {
            return false;
        }
        let (memory_mb, phase) = (home.memory_mb, SpreadPhase::Starting);
        self.spreads.insert(key, Spread { memory_mb, phase, left_at: None, ..spread.clone() });
        true
    }

    /// Whether it is spread there yet.
    fn advance_spread(&mut self, project: &ProjectId, server: &ServerId, event: SpreadEvent) -> Option<bool> {
        let key = (project.clone(), server.clone());
        let spread = self.spreads.get_mut(&key)?;
        if !matches!(event, SpreadEvent::Serve | SpreadEvent::End | SpreadEvent::Gone)
            || (event == SpreadEvent::Gone && spread.left_at.is_none())
        {
            return None;
        }
        match spread.phase.after(event)? {
            SpreadPhase::None => self.spreads.remove(&key).map(|_| false),
            next => {
                spread.phase = next;
                spread.left_at = None;
                Some(true)
            }
        }
    }

    fn drop_on(&mut self, server: &ServerId, cutoff: Timestamp) -> Vec<Spread> {
        if self.servers.get(server).is_none_or(|s| s.last_seen > cutoff) {
            return Vec::new();
        }
        let mut dropped: Vec<Spread> =
            self.spreads.values().filter(|s| &s.server == server).cloned().collect();
        self.spreads.retain(|_, s| &s.server != server);
        dropped.sort_by_key(|s| s.made_at);
        dropped
    }
}

impl MemoryServers {
    /// Takes `step`, kept only if `told` of what it came to.
    fn take(
        &self,
        step: PoolStep<'_>,
        told: impl FnOnce(&Stepped) -> Result<(), String>,
    ) -> Result<Option<Stepped>, ServerStoreError> {
        let mut held = (lock(&self.0), lock(&self.2), lock(&self.3), lock(&self.7));
        let mut made = (held.0.clone(), held.1.clone(), held.2.clone(), held.3.clone());
        let (servers, placements, moves, spreads) = (&mut made.0, &mut made.1, &mut made.2, &mut made.3);
        let Some(stepped) = (Pool { servers, placements, moves, spreads }).step(step) else {
            return Ok(None);
        };
        told(&stepped).map_err(ServerStoreError::Unavailable)?;
        (*held.0, *held.1, *held.2, *held.3) = made;
        Ok(Some(stepped))
    }

    /// Takes a step that nobody is told of: what it came to, if it was taken.
    pub(crate) fn untold(&self, step: PoolStep<'_>) -> Result<Option<Stepped>, ServerStoreError> {
        self.take(step, |_| Ok(()))
    }
}

impl TellsOfThePool<MemoryActivity> for MemoryServers {
    async fn step(
        &self,
        activity: &MemoryActivity,
        step: PoolStep<'_>,
        words: WordsOf<'_>,
    ) -> Result<Option<Stepped>, ServerStoreError> {
        self.take(step, |stepped| activity.say_all(&words(stepped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_the_pool_contract!(((MemoryServers::default(), MemoryActivity::default()), ()));
}
