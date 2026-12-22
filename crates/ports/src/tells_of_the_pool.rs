//! What a team is told of where its apps run: a drain begun or stopped, a move booked, ended or cancelled, an app started
//! again elsewhere, a spread made or ended, a server retired or given up on (decisions 0038, 0071, 0177 and 0178). Each
//! is a compare-and-set that one control plane alone makes, so each is written with its entry, in one step: made first,
//! a store that failed before the entry was written, or a control plane that stopped, left an app somewhere else with
//! nothing to say when or why.

use std::future::Future;

use weft_domain::{
    Move, MoveEvent, MoveId, Placement, ProjectId, ServerId, Spread, SpreadEvent, Standing, TeamId, Timestamp,
};

use crate::{MoveStore, ServerStore, ServerStoreError, SpreadStore, Word};

/// A step of the pool, judged and made as the port method it names is.
#[derive(Debug, Clone, Copy)]
pub enum PoolStep<'a> {
    /// `ServerStore::stand`.
    Stand { server: &'a ServerId, from: Standing, to: Standing, keep_one_active: bool },
    /// `ServerStore::retire`, or `ServerStore::drain_and_retire` with `drain`.
    Retire { server: &'a ServerId, drain: bool },
    /// `ServerStore::bury`.
    Bury { server: &'a ServerId, team: &'a TeamId, now: Timestamp },
    /// `server` drains, as it stood active, and `first` is booked off it if it may be: whether it was is
    /// `Stepped::booked`.
    Drain { server: &'a ServerId, keep_one_active: bool, first: Option<&'a Move> },
    /// `MoveStore::book`.
    Book(&'a Move),
    /// `MoveStore::advance`.
    Advance { id: &'a MoveId, event: MoveEvent, now: Timestamp },
    /// `MoveStore::advance` by `MoveEvent::Cancel`, for `why`; and `undrain`, if it was draining, takes apps again
    /// (`Stepped::takes_apps_again`).
    Cancel { id: &'a MoveId, now: Timestamp, why: Option<&'a str>, undrain: Option<&'a ServerId> },
    /// `MoveStore::fail_over`: the moves it ended are `Stepped::caught`.
    FailOver { app: &'a Placement, to: &'a ServerId, cutoff: Timestamp, now: Timestamp, why: &'a str },
    /// `SpreadStore::spread`.
    Spread { spread: &'a Spread, cutoff: Timestamp },
    /// `SpreadStore::advance_spread`: whether the spread is there yet is `Stepped::still_spread`.
    AdvanceSpread { project: &'a ProjectId, server: &'a ServerId, event: SpreadEvent },
    /// `SpreadStore::drop_on`: the spreads it dropped, one at least, are `Stepped::dropped`.
    DropOn { server: &'a ServerId, cutoff: Timestamp },
}

/// What a step came to, for the words that tell of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stepped {
    pub booked: bool,
    pub takes_apps_again: bool,
    pub still_spread: bool,
    pub caught: Vec<Move>,
    pub dropped: Vec<Spread>,
}

/// The words for what a step came to.
pub type WordsOf<'a> = &'a (dyn Fn(&Stepped) -> Vec<Word> + Send + Sync);

/// The pool, changed with the words that tell of it. `A` is the activity log, kept in the same store.
///
/// `step` takes `step`, and writes in `activity` the words `words` has for what it came to, in that order: the change
/// and every word of it, or nothing. `None` when the store refused the step, as the method it names would: nothing is
/// written then, and whoever made the change told it. A step that nobody is told of (an agent's report, the names of a
/// move seen) is taken by the plain methods.
pub trait TellsOfThePool<A: ?Sized>: ServerStore + MoveStore + SpreadStore {
    fn step(
        &self,
        activity: &A,
        step: PoolStep<'_>,
        words: WordsOf<'_>,
    ) -> impl Future<Output = Result<Option<Stepped>, ServerStoreError>> + Send;
}
