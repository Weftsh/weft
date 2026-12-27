//! What another control plane commits between two calls of the stores one after the other: a test says it, and it
//! happens once, right after the next read of where apps are placed or spread, or of a team's servers or its edge, or
//! right before the next booking of a move.

use std::fmt;
use std::sync::Mutex;

use weft_domain::{Placement, TeamId};

use crate::lock;
use crate::reads::Reads;
use crate::servers::MemoryServers;

type Change = Box<dyn FnOnce(&MemoryServers) + Send>;

#[derive(Default)]
pub(crate) struct Between(Mutex<Option<Change>>);

impl fmt::Debug for Between {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if lock(&self.0).is_some() { "Between(waiting)" } else { "Between(nothing)" })
    }
}

/// The reads of one team's servers and of its edge: how many there were, and what happens after the next. Also what
/// happens before the next booking.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    reads: Reads,
    between: Between,
    booking: Between,
    /// How often an app's newest move was read.
    pub(crate) last_moves: Reads,
}

impl MemoryServers {
    /// Has `change` happen right after the next read of a team's servers, of its edge or of the whole fleet,
    /// whichever comes first.
    pub fn after_the_next_look(&self, change: impl FnOnce(&Self) + Send + 'static) {
        *lock(&self.11.between.0) = Some(Box::new(change));
    }

    /// Has `change` happen right before the next booking of a move, after everything its caller read to choose it.
    pub fn before_the_next_booking(&self, change: impl FnOnce(&Self) + Send + 'static) {
        *lock(&self.11.booking.0) = Some(Box::new(change));
    }

    /// Whatever a test has happen before a booking, once.
    pub(crate) fn about_to_book(&self) {
        let change = lock(&self.11.booking.0).take();
        if let Some(change) = change {
            change(self);
        }
    }

    /// How often one team's servers, its edge or the whole fleet were read.
    pub fn looks(&self) -> usize {
        self.11.reads.so_far()
    }

    /// How often an app's newest move was read: how many apps were asked whether they may move.
    pub fn apps_asked(&self) -> usize {
        self.11.last_moves.so_far()
    }

    /// `read`, of a team's servers or its edge, or of the whole fleet, counted, once whatever a test has happen after it
    /// has happened.
    pub(crate) fn looked<T>(&self, read: T) -> T {
        self.11.reads.one_more();
        let change = lock(&self.11.between.0).take();
        if let Some(change) = change {
            change(self);
        }
        read
    }

    /// Has `change` happen right after the next read of placements or spreads, before that read's caller makes
    /// another.
    pub fn after_the_next_read(&self, change: impl FnOnce(&Self) + Send + 'static) {
        *lock(&self.10.0) = Some(Box::new(change));
    }

    /// `read`, once whatever a test has happen after it has happened.
    pub(crate) fn then_changed<T>(&self, read: T) -> T {
        let change = lock(&self.10.0).take();
        if let Some(change) = change {
            change(self);
        }
        read
    }

    /// The placements on `team`'s servers: one read, of no other team's rows.
    pub(crate) fn placed_in(&self, team: &TeamId) -> Vec<Placement> {
        let placed = {
            let servers = lock(&self.0);
            let theirs = |p: &&Placement| servers.get(&p.server).is_some_and(|s| &s.team == team);
            lock(&self.2).values().filter(theirs).cloned().collect()
        };
        self.then_changed(placed)
    }
}
