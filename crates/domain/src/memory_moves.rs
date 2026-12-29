//! Whether an app whose waiting deploy needs more memory than its server has left moves for it, and to which server, or
//! why it stays (decision 0257, choice 6): `Target` in `specs/tla/AppMemory.tla`. What books the move and what says why
//! the deploy waits (`memory_move_words`) both ask here, so that they never differ.

use std::cmp::Reverse;

use crate::ids::{ServerId, TeamId};
use crate::moves::{Move, MoveCause, busy, with_bookings};
use crate::placement::{MemoryFigures, Need, Placement, ServerCapacity, capacities, place};
use crate::server::{ServerRecord, Standing};
use crate::spreads::{Spread, with_spreads};
use crate::time::Timestamp;
use crate::{Arch, CustomDomain, EnvTarget, known_to_differ};

#[path = "memory_move_words.rs"]
mod words;
pub use words::{NewServerMemory, ShortWhereItRuns};

/// An app whose newest waiting deploy finds too little memory on its server (`Short` in the model), which whoever asks
/// has found out, and what it is judged by, all as it is `now`.
#[derive(Debug, Clone, Copy)]
pub struct ShortOfMemory<'a> {
    pub app: &'a Placement,
    /// Whose app it is: no server of another team is weighed or named.
    pub team: &'a TeamId,
    /// What its project says now.
    pub figures: &'a MemoryFigures,
    /// Whether its project is taken down.
    pub taken_down: bool,
    /// Each custom domain that reaches its project's production by an address (`points_by_address`).
    pub pinned_by: &'a [CustomDomain],
    /// Whether its own server alone has its build (`only_build_here`); `None` where that cannot be told now.
    pub only_build_here: Option<bool>,
    pub servers: &'a [ServerRecord],
    pub placements: &'a [Placement],
    pub moves: &'a [Move],
    pub spreads: &'a [Spread],
    /// The moves of it for memory that were cancelled since that deploy was made (`refused` in the model).
    pub cancelled: &'a [Move],
    pub now: Timestamp,
}

/// What becomes of the app, which needs `memory_mb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryMove {
    To {
        server: ServerId,
        memory_mb: u64,
    },
    Stays {
        memory_mb: u64,
        why: Stays,
        /// Where a move holds it (`why`) and no server would do once the moves under way are over either: the reason it
        /// stays for then. Only the words go by it (decision 2005).
        once_over: Option<Stays>,
    },
}

/// The servers with room that a reason passes by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedBy {
    pub servers: Vec<ServerId>,
    /// Whether no other server that takes the app has room, so that words may call these the only ones.
    pub only_these: bool,
}

/// Why it stays, in the order it is asked: the first that is true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stays {
    TakenDown,
    /// This domain reaches it by its server's address, which only the domain's owner can point at another.
    Pinned(CustomDomain),
    /// It came from a folder and the team has no bucket, so no other server can get its build.
    OnlyBuildHere,
    /// Whether another server can get its build cannot be told now.
    BuildUnknown,
    /// Its server is draining, and the drain moves it.
    Draining,
    /// Its own last move is not over.
    Moving {
        to: ServerId,
        cause: MoveCause,
        /// What it holds there.
        memory_mb: u64,
    },
    /// It would go once the move that `server` takes part in is over: its own, or the one it would go to.
    AwaitsMove {
        server: ServerId,
    },
    /// Each server with room that would else do cancelled a move for this deploy: the newest, and its reason.
    Cancelled {
        server: ServerId,
        why: Option<String>,
    },
    /// These, which have room, would do once their agents are updated: that those do not take figures is all that is in
    /// the way.
    OlderAgents(PassedBy),
    /// These, which have room, are known to have another kind of processor than its server.
    OtherProcessor(PassedBy),
    /// These run a spread of it, and are all that have room: any other would have been counted for a reason before.
    RunsSpread(Vec<ServerId>),
    /// No server that takes it has room: the most there is, and where.
    NoRoom {
        most_free_mb: u64,
        server: ServerId,
    },
    /// No other server that is online takes it.
    NoOtherServer,
}

impl Stays {
    /// Whether something else than servers keeps it where it is, so that none, whichever is added, gets it.
    #[must_use]
    pub const fn whatever_the_servers(&self) -> bool {
        matches!(self, Self::TakenDown | Self::Pinned(_) | Self::OnlyBuildHere | Self::BuildUnknown)
    }

    /// Whether it stays only because none of the servers there are will do, so that another one might.
    #[must_use]
    pub const fn for_want_of_a_server(&self) -> bool {
        match self {
            Self::NoRoom { .. }
            | Self::NoOtherServer
            | Self::OlderAgents(_)
            | Self::RunsSpread(_)
            | Self::OtherProcessor(_) => true,
            Self::TakenDown
            | Self::Pinned(_)
            | Self::OnlyBuildHere
            | Self::BuildUnknown
            | Self::Draining
            | Self::Moving { .. }
            | Self::Cancelled { .. }
            | Self::AwaitsMove { .. } => false,
        }
    }
}

/// What a server that Weft would add does for the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewServer {
    /// Nothing is needed: the app goes to this one, now or once the move under way there is over.
    HasOne(ServerId),
    /// The app could go to the new one, if that has the room.
    Helps,
    /// The app would stay where it is all the same.
    NoHelp,
}

impl ShortOfMemory<'_> {
    #[must_use]
    pub fn decide(&self) -> MemoryMove {
        let need = Need::by_figures(self.app.environment, self.figures);
        let memory_mb = need.memory_mb;
        if let Some(why) = self.stays_wherever_there_is_room() {
            return MemoryMove::Stays { memory_mb, once_over: self.once_over(&why, &need), why };
        }
        match self.target(&need) {
            Ok(server) => MemoryMove::To { server, memory_mb },
            Err(why) => MemoryMove::Stays { memory_mb, why, once_over: None },
        }
    }

    /// What a new server whose processor is of `kind` does for it, by what `decide` answers.
    #[must_use]
    pub fn new_server(&self, kind: Arch) -> NewServer {
        let why = match self.decide() {
            MemoryMove::To { server, .. } => return NewServer::HasOne(server),
            MemoryMove::Stays { why, .. } => why,
        };
        match why {
            Stays::AwaitsMove { server } if server != self.app.server => NewServer::HasOne(server),
            why if why.for_want_of_a_server() && self.would_do_on_a_new(kind) => NewServer::Helps,
            _ => NewServer::NoHelp,
        }
    }

    /// Whether what runs now may run on a new server of `kind`, and no move was cancelled for this deploy, on whichever
    /// server: where each one fails, every new server would be made, fail and be destroyed, and the next look would add
    /// another.
    fn would_do_on_a_new(&self, kind: Arch) -> bool {
        let its = self.record(&self.app.server).and_then(|its| its.arch);
        self.cancelled.is_empty() && !known_to_differ(its, Some(kind))
    }

    /// Why it stays whatever room the other servers have.
    fn stays_wherever_there_is_room(&self) -> Option<Stays> {
        let app = self.app;
        if self.taken_down {
            return Some(Stays::TakenDown);
        }
        if let Some(domain) = self.pinned_by.first().filter(|_| app.environment == EnvTarget::Production) {
            return Some(Stays::Pinned(domain.clone()));
        }
        match self.only_build_here {
            Some(true) => return Some(Stays::OnlyBuildHere),
            None => return Some(Stays::BuildUnknown),
            Some(false) => {}
        }
        if self.record(&app.server).is_some_and(|its| its.standing == Standing::Draining) {
            return Some(Stays::Draining);
        }
        if let Some(own) = self.moves.iter().find(|m| m.phase.in_flight() && m.of(app)) {
            return Some(Stays::Moving { to: own.to.clone(), cause: own.cause, memory_mb: own.memory_mb });
        }
        busy(&app.server, self.moves).then(|| Stays::AwaitsMove { server: app.server.clone() })
    }

    /// Where `why` it stays is a move: why it would stay all the same with every move under way over, its own server too
    /// small still. Each other app is counted where it goes. What its own move holds is free to it, so that one is left out.
    fn once_over(&self, why: &Stays, need: &Need) -> Option<Stays> {
        match why {
            // It goes to where its whole figure is held for it.
            Stays::Moving { to, cause: MoveCause::Memory, memory_mb }
                if to != &self.app.server && *memory_mb >= need.memory_mb =>
            {
                return None;
            }
            Stays::Moving { .. } | Stays::AwaitsMove { .. } => {}
            _ => return None,
        }
        let mut placements = self.placements.to_vec();
        for placed in placements.iter_mut().filter(|p| !self.is_the_app(p)) {
            if let Some(goes) = self.moves.iter().find(|m| m.phase.holds_room() && m.of(placed)) {
                placed.server = goes.to.clone();
                placed.memory_mb = goes.memory_mb;
            }
        }
        let then = ShortOfMemory { placements: &placements, moves: &[], ..*self };
        let its_own = then.room().into_iter().find(|c| c.id == self.app.server);
        let fits_there =
            its_own.is_some_and(|c| c.free_mb().saturating_add(self.app.memory_mb) >= need.memory_on(&c));
        if fits_there { None } else { then.target(need).err() }
    }

    fn is_the_app(&self, placed: &Placement) -> bool {
        placed.project == self.app.project && placed.environment == self.app.environment
    }

    /// The server it goes to, or why none of the others will do. A server with room that is passed by counts for the
    /// first reason here that holds for it.
    fn target(&self, need: &Need) -> Result<ServerId, Stays> {
        let others = self.others(need);
        let mut roomy = others.clone();
        roomy.retain(|c| c.free_mb() >= need.memory_mb);
        let (waiting, ready): (Vec<_>, Vec<_>) =
            roomy.iter().filter(|c| self.would_do(c)).cloned().partition(|c| busy(&c.id, self.moves));
        if let Ok(server) = place(need, &ready) {
            return Ok(server);
        }
        if let Ok(server) = place(need, &waiting) {
            return Err(Stays::AwaitsMove { server });
        }
        let by_one_with_room = self.cancelled.iter().filter(|m| roomy.iter().any(|c| c.id == m.to));
        if let Some(newest) = by_one_with_room.min_by_key(|m| Reverse(m.changed_at)) {
            return Err(Stays::Cancelled { server: newest.to.clone(), why: newest.why.clone() });
        }
        let those = |passed_by: &dyn Fn(&ServerCapacity) -> bool| {
            let mut ids: Vec<_> = roomy.iter().filter(|c| passed_by(c)).map(|c| c.id.clone()).collect();
            ids.sort();
            let only_these = ids.len() == roomy.len();
            Some(PassedBy { servers: ids, only_these }).filter(|these| !these.servers.is_empty())
        };
        if let Some(these) = those(&|c| !c.takes_memory && self.may_hold(&c.id)) {
            return Err(Stays::OlderAgents(these));
        }
        if let Some(these) = those(&|c| self.differs(&c.id)) {
            return Err(Stays::OtherProcessor(these));
        }
        if let Some(these) = those(&|c| self.spread_on(&c.id)) {
            return Err(Stays::RunsSpread(these.servers));
        }
        let most = others.iter().max_by_key(|c| (c.free_mb(), Reverse(&c.id)));
        Err(most.map_or(Stays::NoOtherServer, |c| Stays::NoRoom {
            most_free_mb: c.free_mb(),
            server: c.id.clone(),
        }))
    }

    /// Each server, with what is placed, booked and spread there.
    fn room(&self) -> Vec<ServerCapacity> {
        let room = with_bookings(capacities(self.servers, self.placements, None, self.now), self.moves);
        with_spreads(room, self.spreads)
    }

    /// The team's other servers that are active, online and take the app by their labels.
    fn others(&self, need: &Need) -> Vec<ServerCapacity> {
        let mut room = self.room();
        room.retain(|c| {
            let of_the_team = self.record(&c.id).is_some_and(|its| &its.team == self.team);
            of_the_team && c.id != self.app.server && c.online && c.labels.contains(&need.label)
        });
        room
    }

    /// Whether the app may go to this server, which has room, once no other move is under way there.
    fn would_do(&self, server: &ServerCapacity) -> bool {
        let cancelled = self.cancelled.iter().any(|m| m.to == server.id);
        !cancelled && server.takes_memory && self.may_hold(&server.id)
    }

    /// Whether nothing about `server` that an update of its agent leaves as it is keeps the app away.
    fn may_hold(&self, server: &ServerId) -> bool {
        !self.differs(server) && !self.spread_on(server)
    }

    /// Whether what runs now, which starts there first, may not run on `server`.
    fn differs(&self, server: &ServerId) -> bool {
        let kind = |id: &ServerId| self.record(id).and_then(|its| its.arch);
        known_to_differ(kind(&self.app.server), kind(server))
    }

    /// Whether `server` runs a spread of the app: the store refuses a move there (decision 0178).
    fn spread_on(&self, server: &ServerId) -> bool {
        let of_the_app = |s: &&Spread| s.project == self.app.project && &s.server == server;
        self.app.environment == EnvTarget::Production
            && self.spreads.iter().filter(of_the_app).any(|s| s.phase.runs())
    }

    fn record(&self, server: &ServerId) -> Option<&ServerRecord> {
        self.servers.iter().find(|its| &its.id == server)
    }
}

#[cfg(test)]
#[path = "memory_moves_tests.rs"]
mod tests;
