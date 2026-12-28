//! Which teams the moves loop has something to do for (decision 0071), as of one look at every team's rows. The other
//! teams' turns would change nothing, so the loop takes none for them, and a pass in which everything waits for an agent
//! reads as much for ten teams as for two.
//!
//! Each reason here is a step of `Moving::step`, `Moving::make_room`, `Moving::end_unrouted_spreads`,
//! `Moving::carry_unrouted` or `MovesLed::lead`. A new step there needs its reason here, or it is never taken: the control
//! plane's property test holds the two together. A reason may be given where the turn then finds nothing to do, since a
//! turn reads for itself.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::abuse::Takedown;
use weft_domain::moves::busy;
use weft_domain::{
    Connection, EnvTarget, Job, Move, Need, Placement, Project, ProjectId, ServerId, ServerRecord, Spread,
    SpreadEvent, SpreadPhase, Standing, TeamId, Timestamp,
};

/// What was read of every team, once.
#[derive(Debug, Clone, Copy)]
pub struct MovesLook<'a> {
    /// The moves in flight.
    pub moves: &'a [Move],
    /// Those of `moves` whose app nothing routes, is taken down or is stopped (`unrouted_of`).
    pub unrouted: &'a [&'a Move],
    /// Every server but the retired.
    pub fleet: &'a [ServerRecord],
    /// Where apps are placed, read after `moves`.
    pub placements: &'a [Placement],
    pub spreads: &'a [Spread],
    pub projects: &'a [Project],
    /// The takedowns of the projects with a spread. Needed only where a spread may end (`may_end`).
    pub taken_down: &'a [Takedown],
    /// The apps that have less memory than their projects say (`short_of_memory`).
    pub short: &'a [Short<'a>],
    /// The jobs that wait for a server. Needed only for the projects of `short`.
    pub waiting: &'a [Job],
}

/// An app with less memory set aside than its project says now, on a server whose agent takes figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Short<'a> {
    pub project: &'a Project,
    pub environment: EnvTarget,
}

impl MovesLook<'_> {
    /// The teams with something due at `now`. `names_published`: whether Weft publishes names.
    pub fn due(&self, now: Timestamp, names_published: bool) -> BTreeSet<TeamId> {
        let moves = self.moves.iter().filter(|m| self.move_is_due(m, now, names_published)).map(|m| &m.team);
        let unrouted = self.unrouted.iter().map(|m| &m.team);
        let drains = self.fleet.iter().filter(|s| drains(s) && self.gives_up_an_app(s)).map(|s| &s.team);
        let spreads = self.spreads.iter().filter(|s| self.spread_is_due(s)).map(|s| &s.team);
        let short = self.waiting_for_memory().map(|app| &app.project.team);
        moves.chain(unrouted).chain(drains).chain(spreads).chain(short).cloned().collect()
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

    /// Those of `short` that a deploy waits for.
    fn waiting_for_memory(&self) -> impl Iterator<Item = &Short<'_>> {
        let deploys = self.waiting.iter().filter(|job| job.kind.is_deploy());
        let waits: BTreeSet<(&ProjectId, EnvTarget)> = deploys.map(|job| job.kind.app()).collect();
        self.short.iter().filter(move |app| waits.contains(&(&app.project.id, app.environment)))
    }

    /// Whether `spread` is leaving, or is to end: its project is private, stopped, gone or taken down.
    fn spread_is_due(&self, spread: &Spread) -> bool {
        let its = |project: &&Project| project.id == spread.project && project.team == spread.team;
        let spreads = |project: &Project| !project.access.private && project.stopped.is_none();
        let open = || self.projects.iter().find(its).is_some_and(spreads);
        let down = || self.taken_down.iter().any(|takedown| takedown.project == spread.project);
        spread.phase == SpreadPhase::Leaving || (may_end(spread) && (!open() || down()))
    }
}

/// The apps of `placements` that have less set aside than their projects say now, on those of `fleet` whose agents take
/// figures. An agent from before them holds an app to a figure of its own, whatever its project says.
pub fn short_of_memory<'a>(
    fleet: &[ServerRecord],
    placements: &[Placement],
    projects: &'a [Project],
) -> Vec<Short<'a>> {
    // Looked up, never searched: there are as many as all teams have.
    let takes_memory: BTreeSet<&ServerId> = fleet.iter().filter(|s| s.takes_memory).map(|s| &s.id).collect();
    let projects: BTreeMap<&ProjectId, &Project> = projects.iter().map(|p| (&p.id, p)).collect();
    let short = |placed: &Placement| {
        let (project, environment) = (*projects.get(&placed.project)?, placed.environment);
        let need_mb = Need::by_figures(environment, &project.memory).memory_by_agent(true);
        (placed.memory_mb < need_mb).then_some(Short { project, environment })
    };
    placements.iter().filter(|p| takes_memory.contains(&p.server)).filter_map(short).collect()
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
