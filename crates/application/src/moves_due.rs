//! Which teams the moves loop has something to do for (decision 0071), as of one look at every team's rows. The other
//! teams' turns would change nothing, so the loop takes none for them, and a pass in which everything waits for an agent
//! reads as much for ten teams as for two.
//!
//! Each reason here is a step of `Moving::step`, `Moving::end_unrouted_spreads`, `Moving::carry_unrouted` or
//! `MovesLed::lead`. A new step there needs its reason here, or it is never taken: the control plane's property test
//! holds the two together. A reason may be given where the turn then finds nothing to do, since a turn reads for itself.

use std::collections::BTreeSet;

use weft_domain::abuse::Takedown;
use weft_domain::moves::busy;
use weft_domain::{
    Connection, Move, Placement, Project, ServerRecord, Spread, SpreadEvent, SpreadPhase, Standing, TeamId,
    Timestamp,
};

/// What was read of every team, once.
#[derive(Debug, Clone, Copy)]
pub struct MovesLook<'a> {
    /// The moves in flight.
    pub moves: &'a [Move],
    /// Those of `moves` whose app nothing routes or is taken down (`unrouted_of`).
    pub unrouted: &'a [&'a Move],
    /// Every server but the retired.
    pub fleet: &'a [ServerRecord],
    /// Where apps are placed, read after `moves`. Needed only where a server drains (`drains`).
    pub placements: &'a [Placement],
    pub spreads: &'a [Spread],
    /// Every project, and the takedowns of those with a spread. Needed only where a spread may end (`may_end`).
    pub projects: &'a [Project],
    pub taken_down: &'a [Takedown],
}

impl MovesLook<'_> {
    /// The teams with something due at `now`. `names_published`: whether Weft publishes names.
    pub fn due(&self, now: Timestamp, names_published: bool) -> BTreeSet<TeamId> {
        let moves = self.moves.iter().filter(|m| self.move_is_due(m, now, names_published)).map(|m| &m.team);
        let unrouted = self.unrouted.iter().map(|m| &m.team);
        let drains = self.fleet.iter().filter(|s| drains(s) && self.gives_up_an_app(s)).map(|s| &s.team);
        let spreads = self.spreads.iter().filter(|s| self.spread_is_due(s)).map(|s| &s.team);
        moves.chain(unrouted).chain(drains).chain(spreads).cloned().collect()
    }

    fn move_is_due(&self, moving: &Move, now: Timestamp, names_published: bool) -> bool {
        moving.waits_to_be_led()
            || (moving.phase.holds_room() && (moving.overdue(now) || !self.is_online(moving, now)))
            || moving.start_overdue(now)
            || (moving.led_at.is_some() && moving.names_at.is_none() && !names_published)
            || moving.window_over(now)
    }

    /// Whether `moving`'s target is in the fleet and calls in.
    fn is_online(&self, moving: &Move, now: Timestamp) -> bool {
        self.fleet.iter().any(|s| s.id == moving.to && s.connection(now) == Connection::Online)
    }

    /// Whether the draining `server` has an app to book a move for: one placed on it that is not moving, while no move
    /// under way touches the server.
    fn gives_up_an_app(&self, server: &ServerRecord) -> bool {
        let in_flight = |p: &Placement| self.moves.iter().any(|m| m.phase.in_flight() && m.of(p));
        !busy(&server.id, self.moves)
            && self.placements.iter().any(|p| p.server == server.id && !in_flight(p))
    }

    /// Whether `spread` is leaving, or is to end: its project is private, gone or taken down.
    fn spread_is_due(&self, spread: &Spread) -> bool {
        let its = |project: &&Project| project.id == spread.project && project.team == spread.team;
        let open = || self.projects.iter().find(its).is_some_and(|project| !project.access.private);
        let down = || self.taken_down.iter().any(|takedown| takedown.project == spread.project);
        spread.phase == SpreadPhase::Leaving || (may_end(spread) && (!open() || down()))
    }
}

/// Whether `server` drains.
pub fn drains(server: &ServerRecord) -> bool {
    server.standing == Standing::Draining
}

/// Whether `spread` starts or serves, and so ends where its project spreads no more.
pub fn may_end(spread: &Spread) -> bool {
    spread.phase.after(SpreadEvent::End).is_some()
}

#[cfg(test)]
#[path = "moves_due_tests.rs"]
mod tests;
