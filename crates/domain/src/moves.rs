//! Moving an app from one server to another, as `specs/tla/Moves.tla` models it (decision 0071): booked onto the
//! target, its build staged there, handed over by the server it leaves, switched by compare-and-set, started on the
//! target, then done once the leaving router's forwarding window has passed. A move whose target fails after the
//! switch is ended by the failover that starts the app elsewhere (decision 0177). `TRANSITIONS` is mirrored 1:1 by
//! the model's `Transitions`, and a conformance test fails if the two differ.
//!
//! A move holds room on its target from its booking until the switch, so nothing placed meanwhile takes it; a
//! server moves one app off it and takes one app moving onto it at a time, until that app runs on its target.

use std::time::Duration;

#[path = "moves_led.rs"]
pub mod led;

use crate::env::EnvTarget;
use crate::ids::{MoveId, ProjectId, ServerId, TeamId};
use crate::placement::{Need, Placement, ServerCapacity};
use crate::time::Timestamp;

/// How long the leaving router forwards after the app's names point at the target: well past the minute a resolver
/// may keep the old answer (`crate::dns::RECORD_TTL_SECONDS`).
pub const FORWARD_WINDOW: Duration = Duration::from_secs(10 * 60);

/// How long a move may wait between its booking and the switch before it is cancelled: room for a build of the
/// app on the target, and for the leaving server to hand it over.
pub const SWITCH_DEADLINE: Duration = Duration::from_secs(45 * 60);

/// How long the target may take to say it runs the app it was handed before the move goes on without its word: well
/// past the slowest start, of an app whose image is on the server already. The app is placed there either way.
pub const START_DEADLINE: Duration = Duration::from_secs(15 * 60);

/// How long after its booking a move is led at the latest, whatever certificates its target lacks: the server it leaves
/// stays up, billed, until then. Past most outages of the authority; a name it still refuses needs a person.
pub const LEAD_DEADLINE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MovePhase {
    None,
    /// Room is held on the target; its agent is getting the build.
    Booked,
    /// The target has the build; the server it leaves is handing the app over.
    Staged,
    /// Placed on the target, which starts it; the server it left forwards to it.
    Switched,
    /// Running on the target; the server it left forwards until the window passes.
    Started,
    Done,
    /// It did not finish: before the switch, the app stays where it was; after it, its target failed and the
    /// failover started it on another server. A cancelled move is stored as one whichever it was, so a release before
    /// the failover ended any reads it back.
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveEvent {
    Book,
    Stage,
    Cancel,
    Switch,
    Start,
    End,
    /// The target failed after the switch, and the failover starts the app elsewhere.
    Fail,
}

use MoveEvent as E;
use MovePhase as P;

/// Every step between two phases.
pub const TRANSITIONS: &[(MovePhase, MoveEvent, MovePhase)] = &[
    (P::None, E::Book, P::Booked),
    (P::Booked, E::Stage, P::Staged),
    (P::Booked, E::Cancel, P::Cancelled),
    (P::Staged, E::Cancel, P::Cancelled),
    (P::Staged, E::Switch, P::Switched),
    (P::Switched, E::Start, P::Started),
    (P::Switched, E::Fail, P::Cancelled),
    (P::Started, E::End, P::Done),
    (P::Started, E::Fail, P::Cancelled),
];

impl MovePhase {
    pub const ALL: [Self; 7] =
        [Self::None, Self::Booked, Self::Staged, Self::Switched, Self::Started, Self::Done, Self::Cancelled];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Booked => "booked",
            Self::Staged => "staged",
            Self::Switched => "switched",
            Self::Started => "started",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|phase| phase.as_str() == text)
    }

    /// Where `event` takes a move in this phase, if it may happen at all.
    pub fn after(self, event: MoveEvent) -> Option<Self> {
        TRANSITIONS.iter().find(|(from, on, _)| *from == self && *on == event).map(|(_, _, to)| *to)
    }

    /// Booked or staged: the target's room is held for it, and the app is still placed where it was.
    pub const fn holds_room(self) -> bool {
        matches!(self, Self::Booked | Self::Staged)
    }

    /// Not over yet: the app takes no other move, and neither server is removed (the one it left forwards).
    pub const fn in_flight(self) -> bool {
        matches!(self, Self::Booked | Self::Staged | Self::Switched | Self::Started)
    }

    /// From the switch to the end: the app is placed on the target, and the server it left forwards its requests there.
    pub const fn forwards(self) -> bool {
        matches!(self, Self::Switched | Self::Started)
    }

    /// Not running on the target yet: the server it leaves and its target take no other move.
    pub const fn under_way(self) -> bool {
        matches!(self, Self::Booked | Self::Staged | Self::Switched)
    }
}

impl MoveEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Stage => "stage",
            Self::Cancel => "cancel",
            Self::Switch => "switch",
            Self::Start => "start",
            Self::End => "end",
            Self::Fail => "fail",
        }
    }
}

/// Who asked for a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveCause {
    /// A person draining a server.
    Drain,
    /// The autoscaler draining a server it made, as load drops.
    Autoscaler,
    /// A deploy of the app needs more memory than its server has left (`BookForMemory` in `specs/tla/AppMemory.tla`).
    Memory,
}

impl MoveCause {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drain => "drain",
            Self::Autoscaler => "autoscaler",
            Self::Memory => "memory",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Drain, Self::Autoscaler, Self::Memory].into_iter().find(|cause| cause.as_str() == text)
    }
}

/// A server's part in a move, by the move's phase: what its agent and router do with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovePart {
    /// The target, before the switch: it gets the app's build, and neither runs nor serves it.
    Arriving,
    /// The server it leaves, once staged: its router holds the app's requests, and its agent stops it.
    Leaving,
    /// The target, switched: it starts the app, holding requests until it is up.
    Arrived,
    /// The server it left, from the switch to the end: it sends the app's requests to the target.
    Forwarding,
}

/// One move of an app: a project's production, or its previews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub id: MoveId,
    pub team: TeamId,
    pub project: ProjectId,
    pub environment: EnvTarget,
    pub from: ServerId,
    pub to: ServerId,
    /// What the app needs on the target, held there from the booking and set aside for it there from the switch.
    pub memory_mb: u64,
    pub phase: MovePhase,
    pub cause: MoveCause,
    pub booked_at: Timestamp,
    /// When the phase last changed.
    pub changed_at: Timestamp,
    /// When a names pass first left none of the app's names at the server it leaves, once the move was led: the forwarding
    /// window runs from then.
    pub names_at: Option<Timestamp>,
    /// Since when visitors are led to the target (`specs/tla/MovedCertificates.tla`): written once, after the switch.
    pub led_at: Option<Timestamp>,
    /// Why it was cancelled.
    pub why: Option<String>,
}

impl Move {
    /// Whether this move is of the app `placement` places.
    pub fn of(&self, placement: &Placement) -> bool {
        self.project == placement.project && self.environment == placement.environment
    }

    /// Whether it holds on its target what the app needs there, by what it has `set_aside` where it is and whether the
    /// target's agent takes figures (decision 0257). The autoscaler's never gives an app less than it has. One for
    /// memory gives it more, which only an agent that takes figures does.
    pub fn holds_what_it_needs(&self, set_aside: u64, takes_memory: bool) -> bool {
        let need = Need::running_with(self.environment, set_aside);
        match self.cause {
            MoveCause::Autoscaler => need.never_less(takes_memory) == Some(self.memory_mb),
            MoveCause::Drain => need.memory_by_agent(takes_memory) == self.memory_mb,
            MoveCause::Memory => takes_memory && self.memory_mb > set_aside,
        }
    }

    /// What it holds on its target, if it is one for memory.
    pub fn booked_for_memory(&self) -> Option<u64> {
        (self.cause == MoveCause::Memory).then_some(self.memory_mb)
    }

    /// Whether the move touches `server`, leaving it or arriving.
    pub fn touches(&self, server: &ServerId) -> bool {
        &self.from == server || &self.to == server
    }

    /// Whether the forwarding window has passed: the app runs on the target, and for `FORWARD_WINDOW` its names have
    /// pointed there and visitors have been led there.
    pub fn window_over(&self, now: Timestamp) -> bool {
        let passed = |at: Option<Timestamp>| at.is_some_and(|at| now.since(at) >= FORWARD_WINDOW);
        self.phase == MovePhase::Started && passed(self.names_at) && passed(self.led_at)
    }

    /// Whether the app has switched and visitors are not led to the target yet.
    pub fn waits_to_be_led(&self) -> bool {
        self.phase.forwards() && self.led_at.is_none()
    }

    /// `server`'s part in this move now, if it has one. The server it leaves runs the app as ever while the move
    /// is booked, and the target serves it as any app placed there once it has started.
    pub fn part_of(&self, server: &ServerId) -> Option<MovePart> {
        let (leaves, takes) = (&self.from == server, &self.to == server);
        match self.phase {
            MovePhase::Booked | MovePhase::Staged if takes => Some(MovePart::Arriving),
            MovePhase::Staged if leaves => Some(MovePart::Leaving),
            MovePhase::Switched if takes => Some(MovePart::Arrived),
            MovePhase::Switched | MovePhase::Started if leaves => Some(MovePart::Forwarding),
            _ => None,
        }
    }

    /// Whether the server it leaves forwards the app's requests to `server` now: from the switch to the end.
    pub fn forwards_to(&self, server: &ServerId) -> bool {
        &self.to == server && self.phase.forwards()
    }

    /// Whether it has waited too long for the switch and is cancelled.
    pub fn overdue(&self, now: Timestamp) -> bool {
        self.phase.holds_room() && now.since(self.booked_at) >= SWITCH_DEADLINE
    }

    /// Whether the target has had long enough to run the app and has not said it does: one that never starts there.
    pub fn start_overdue(&self, now: Timestamp) -> bool {
        self.phase == MovePhase::Switched && now.since(self.changed_at) >= START_DEADLINE
    }
}

/// The servers' capacities with each booked move's room held on its target.
pub fn with_bookings(mut capacities: Vec<ServerCapacity>, moves: &[Move]) -> Vec<ServerCapacity> {
    for booked in moves.iter().filter(|m| m.phase.holds_room()) {
        if let Some(target) = capacities.iter_mut().find(|c| c.id == booked.to) {
            target.memory_reserved_mb = target.memory_reserved_mb.saturating_add(booked.memory_mb);
        }
    }
    capacities
}

/// Whether `server` is leaving or taking an app now: it takes no other move until that app runs on its target, so
/// it never stages two builds at once. Forwarding windows may overlap.
pub fn busy(server: &ServerId, moves: &[Move]) -> bool {
    moves.iter().any(|m| m.phase.under_way() && m.touches(server))
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
