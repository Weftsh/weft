//! A production served from several of a team's servers (decision 0178), as `specs/tla/Spreads.tla` models it. Its
//! placement is its home, which builds it and runs its crons, workers, background jobs and one-off commands; a spread
//! is its web processes on another of the team's servers, for visitors alone. A spread starts (its own server's
//! routing table alone names it), serves once its agent says the current revision runs there (the app's names and
//! its other routers send to it), leaves (they stop sending to it, but it still runs and serves what reaches it) and
//! is gone once nothing can send to it. `TRANSITIONS` is mirrored 1:1 by the model's `Transitions`, and a
//! conformance test fails if the two differ.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::ids::{ProjectId, ServerId, TeamId};
use crate::placement::{Need, Placement, ServerCapacity, place};
use crate::time::Timestamp;

/// How long a leaving spread keeps serving before it may be gone: the DNS pass that drops it from the app's names,
/// and well past the minute a resolver may keep the old answer, as a move's forwarding window.
pub const LEAVE_WINDOW: Duration = crate::moves::FORWARD_WINDOW;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpreadPhase {
    /// No spread: the store keeps no row for it.
    None,
    /// Its server's agent is taking the build and starting the app; nothing else knows of it.
    Starting,
    /// Its agent said the current revision runs there: the app's names point at it, and its other routers may send
    /// requests to it.
    Serving,
    /// The names and the other routers have stopped pointing at it; it runs and serves until nothing can reach it.
    Leaving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpreadEvent {
    /// The autoscaler spreads the app to a server.
    Spread,
    /// Its agent says the current revision runs there.
    Serve,
    /// The autoscaler, or a drain of its server, ends it: at once while it starts, by leaving once it serves.
    End,
    /// Nothing can send to it any more.
    Gone,
    /// Its server failed: it answers nothing, so it leaves nothing.
    Drop,
    /// The app's home failed, and the failover makes this spread's server the home.
    Promote,
}

use SpreadEvent as E;
use SpreadPhase as P;

/// Every step between two phases.
pub const TRANSITIONS: &[(SpreadPhase, SpreadEvent, SpreadPhase)] = &[
    (P::None, E::Spread, P::Starting),
    (P::Starting, E::Serve, P::Serving),
    (P::Starting, E::End, P::None),
    (P::Serving, E::End, P::Leaving),
    (P::Leaving, E::Gone, P::None),
    (P::Starting, E::Drop, P::None),
    (P::Serving, E::Drop, P::None),
    (P::Leaving, E::Drop, P::None),
    (P::Serving, E::Promote, P::None),
];

impl SpreadPhase {
    pub const ALL: [Self; 4] = [Self::None, Self::Starting, Self::Serving, Self::Leaving];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Starting => "starting",
            Self::Serving => "serving",
            Self::Leaving => "leaving",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|phase| phase.as_str() == text)
    }

    /// Where `event` takes a spread in this phase, if it may happen at all.
    pub fn after(self, event: SpreadEvent) -> Option<Self> {
        TRANSITIONS.iter().find(|(from, on, _)| *from == self && *on == event).map(|(_, _, to)| *to)
    }

    /// Its server runs the app: starting, serving or leaving. It holds the app's room there all that time.
    pub const fn runs(self) -> bool {
        matches!(self, Self::Starting | Self::Serving | Self::Leaving)
    }
}

impl SpreadEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spread => "spread",
            Self::Serve => "serve",
            Self::End => "end",
            Self::Gone => "gone",
            Self::Drop => "drop",
            Self::Promote => "promote",
        }
    }
}

/// A production's web processes on a server other than its home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spread {
    pub team: TeamId,
    pub project: ProjectId,
    pub server: ServerId,
    /// What it sets aside on its server: what its home's placement does, or what an older agent holds it to there.
    pub memory_mb: u64,
    pub phase: SpreadPhase,
    pub made_at: Timestamp,
    /// For a leaving spread, when the app's names were first published without its server (or, where Weft
    /// publishes no names, when the pass that would have first saw it leaving): `LEAVE_WINDOW` runs from then.
    pub left_at: Option<Timestamp>,
}

impl Spread {
    /// Whether nothing can send to this leaving spread any more, so it may be gone: the names have left it for
    /// `LEAVE_WINDOW`, and every other server running the app has fetched a routing table since, so no router still
    /// names it. `others_called` is when each of those servers' agents last called.
    pub fn may_go(&self, now: Timestamp, others_called: &[Timestamp]) -> bool {
        let Some(left_at) = self.left_at.filter(|_| self.phase == SpreadPhase::Leaving) else { return false };
        now.since(left_at) >= LEAVE_WINDOW && others_called.iter().all(|called| *called > left_at)
    }
}

/// Why the store would not spread an app to a server now.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoSpread {
    #[error("{0} is the app's home")]
    Home(ServerId),
    #[error("{0} runs the app already")]
    RunsIt(ServerId),
    #[error("{0} is not taking apps: offline, draining or not labelled for production")]
    NotTaking(ServerId),
    #[error("{server} has {free_mb} MB free, and the app needs {need_mb} MB")]
    NoRoom { server: ServerId, free_mb: u64, need_mb: u64 },
    #[error(
        "{server}'s agent is from before memory settings, and would give the app less than the {has_mb} MB it has"
    )]
    LessMemory { server: ServerId, has_mb: u64 },
}

/// Whether the store may spread the app placed at `home` to `target` now, judged as it holds things then (the
/// model's `Spreadable`): not its home, not a server that runs it already, and a server that takes production apps
/// with room for it beside its placements, spreads and booked moves, whose agent gives it no less memory than its home
/// has set aside (decision 0257). `spreads` are the app's own.
pub fn spreadable(home: &Placement, spreads: &[Spread], target: &ServerCapacity) -> Result<(), NoSpread> {
    let need = Need::running_with(home.environment, home.memory_mb);
    if target.id == home.server {
        return Err(NoSpread::Home(target.id.clone()));
    }
    if spreads.iter().any(|s| s.server == target.id && s.phase.runs()) {
        return Err(NoSpread::RunsIt(target.id.clone()));
    }
    if !target.online || !target.labels.contains(&need.label) {
        return Err(NoSpread::NotTaking(target.id.clone()));
    }
    let Some(need_mb) = need.never_less(target.takes_memory) else {
        return Err(NoSpread::LessMemory { server: target.id.clone(), has_mb: home.memory_mb });
    };
    if target.free_mb() < need_mb {
        return Err(NoSpread::NoRoom { server: target.id.clone(), free_mb: target.free_mb(), need_mb });
    }
    Ok(())
}

/// Where the autoscaler would spread the app placed at `home`: among the servers `may_take` allows (quiet, with an
/// agent that takes spreads, no move under way), the one placement would choose: whose agent takes its
/// figure first, then with the most free memory.
pub fn choose_target(
    home: &Placement,
    spreads: &[Spread],
    capacities: &[ServerCapacity],
    may_take: impl Fn(&ServerId) -> bool,
) -> Option<ServerId> {
    let fit: Vec<ServerCapacity> = capacities
        .iter()
        .filter(|c| may_take(&c.id) && spreadable(home, spreads, c).is_ok())
        .cloned()
        .collect();
    let need = Need::running_with(home.environment, home.memory_mb);
    place(&need, &fit).ok()
}

/// The servers' capacities with each spread's room held on its server, from its start until it is gone.
pub fn with_spreads(mut capacities: Vec<ServerCapacity>, spreads: &[Spread]) -> Vec<ServerCapacity> {
    for spread in spreads.iter().filter(|s| s.phase.runs()) {
        if let Some(server) = capacities.iter_mut().find(|c| c.id == spread.server) {
            server.memory_reserved_mb = server.memory_reserved_mb.saturating_add(spread.memory_mb);
        }
    }
    capacities
}

/// The servers serving the app placed at `home`: the home and each serving spread. Its names point at these, and
/// its routers send to one another among them.
pub fn serving(home: &Placement, spreads: &[Spread]) -> BTreeSet<ServerId> {
    let spread = spreads
        .iter()
        .filter(|s| s.project == home.project && s.phase == SpreadPhase::Serving)
        .map(|s| s.server.clone());
    std::iter::once(home.server.clone()).chain(spread).collect()
}

/// What a drain of `server` does to a spread on it, in the drain's own step: a starting one ends at once, and a
/// serving one leaves. A leaving one is left as it is.
pub fn on_drain(spread: &Spread, server: &ServerId) -> Option<SpreadPhase> {
    if &spread.server != server {
        return None;
    }
    match spread.phase {
        SpreadPhase::Starting | SpreadPhase::Serving => spread.phase.after(SpreadEvent::End),
        SpreadPhase::Leaving | SpreadPhase::None => None,
    }
}

#[cfg(test)]
#[path = "spreads_tests.rs"]
mod tests;
