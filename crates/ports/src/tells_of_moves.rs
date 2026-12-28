//! What a team is told of the moves of its apps, written with the step it tells of (`specs/tla/StepTold.tla`). Written
//! after it, a store that failed in between, or a control plane that stopped, left a move that had gone on and a team
//! that was never told: the next look finds nothing left to do.

use std::future::Future;

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{Move, MoveEvent, MoveId, Placement, ServerId, Timestamp};

use crate::{MoveStore, ServerStoreError, Word};

/// An app to start on another server, its own having failed: what `MoveStore::fail_over` takes.
#[derive(Debug, Clone, Copy)]
pub struct FailedApp<'a> {
    pub app: &'a Placement,
    pub to: &'a ServerId,
    pub memory_mb: u64,
    pub cutoff: Timestamp,
    pub now: Timestamp,
    /// Why a move that had switched the app onto the server that failed is stopped.
    pub why: &'a str,
}

/// What a booking holds to beside what every one does (`MoveStore::book`), judged in the same step.
#[derive(Debug, Clone, Copy)]
pub enum OnlyWhile<'a> {
    Allowed,
    /// The server it leaves drains for its cause, as `MoveStore::book_drain` has it.
    Drained,
    /// The pool is as it was seen when the move was decided, as `MoveStore::book_even` has it.
    Seen(&'a EvenSeen),
}

/// The steps of a move, each with the word that tells of it, by the store that keeps the moves. `A` is the activity log,
/// which it keeps too.
///
/// `book_telling` books a move as `MoveStore::book` does, `only` while that holds too, and writes `word`, which is of the
/// move's team, in the same step, both or neither: a booking that is refused tells nobody, and a word that cannot be
/// written leaves no move and holds no room.
///
/// `advance_telling` takes a step as `MoveStore::advance` does, and writes `word`, which is of the move's team, in the
/// same step, both or neither: a step that is not taken tells nobody, so of control planes taking one at once one alone
/// tells, and a word that cannot be written leaves the move and its app as they were.
///
/// `cancel_telling` calls a move off as `MoveStore::advance` does by `MoveEvent::Cancel`, and stops the drain it was part
/// of in the same step: the server it was leaving goes from draining back to active, as `ServerStore::stand` has it, for
/// the autoscaler where the move is the autoscaler's, so a person's drain goes on. A move for memory is part of no drain.
/// `frees` is written where that server takes apps again by this step, `stays` where it stands as it did. As
/// `advance_telling`, it is all of it or nothing.
///
/// `lead_telling` leads the move's visitors as `MoveStore::lead` does, once and only between the switch and the move's
/// end, and writes `word` in the same step as `advance_telling` does.
///
/// `fail_over_telling` starts the app of `failed` elsewhere by the rules of `MoveStore::fail_over`, and writes `word` in
/// the same step. `stopped` is the move the caller read as having switched the app onto the server that failed, and the
/// word that tells of its end: written too, before `word`, only if this step is what ended that move. A step that would
/// end a move `stopped` does not name is not taken, for the next look to read that move and tell of it. One the store
/// cannot read ends without a word: no look ever reads it.
pub trait TellsOfMoves<A: ?Sized>: MoveStore {
    fn book_telling(
        &self,
        activity: &A,
        booking: Move,
        only: OnlyWhile<'_>,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn advance_telling(
        &self,
        activity: &A,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn cancel_telling(
        &self,
        activity: &A,
        id: &MoveId,
        now: Timestamp,
        why: Option<&str>,
        frees: &Word,
        stays: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn lead_telling(
        &self,
        activity: &A,
        id: &MoveId,
        at: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn fail_over_telling(
        &self,
        activity: &A,
        failed: FailedApp<'_>,
        word: &Word,
        stopped: Option<(&MoveId, &Word)>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}
