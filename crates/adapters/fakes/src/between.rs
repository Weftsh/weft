//! What another control plane commits between two reads of the stores one after the other: a test says it, and it
//! happens once, right after the next read of where apps are placed or spread, or of a team's servers or its edge.

use std::fmt;
use std::sync::Mutex;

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

/// The reads of one team's servers and of its edge: how many there were, and what happens after the next.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    reads: Reads,
    between: Between,
    /// How often an app's newest move was read.
    pub(crate) last_moves: Reads,
}

impl MemoryServers {
    /// Has `change` happen right after the next read of a team's servers or of its edge, whichever comes first.
    pub fn after_the_next_look(&self, change: impl FnOnce(&Self) + Send + 'static) {
        *lock(&self.11.between.0) = Some(Box::new(change));
    }

    /// How often one team's servers or its edge were read.
    pub fn looks(&self) -> usize {
        self.11.reads.so_far()
    }

    /// How often an app's newest move was read: how many apps were asked whether they may move.
    pub fn apps_asked(&self) -> usize {
        self.11.last_moves.so_far()
    }

    /// `read`, of a team's servers or its edge, counted, once whatever a test has happen after it has happened.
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
}
