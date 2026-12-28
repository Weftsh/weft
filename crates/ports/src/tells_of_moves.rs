//! What a team is told of the moves of its apps, written with the step it tells of (`specs/tla/StepTold.tla`). Written
//! after it, a store that failed in between, or a control plane that stopped, left a move that had gone on and a team
//! that was never told: the next look finds nothing left to do.

use std::future::Future;

use weft_domain::{MoveEvent, MoveId, Timestamp};

use crate::{MoveStore, ServerStoreError, Word};

/// The steps of a move, each with the word that tells of it, by the store that keeps the moves. `A` is the activity log,
/// which it keeps too.
///
/// `advance_telling` takes a step as `MoveStore::advance` does, and writes `word`, which is of the move's team, in the
/// same step, both or neither: a step that is not taken tells nobody, so of control planes taking one at once one alone
/// tells, and a word that cannot be written leaves the move and its app as they were.
///
/// `lead_telling` leads the move's visitors as `MoveStore::lead` does, once and only between the switch and the move's
/// end, and writes `word` in the same step as `advance_telling` does.
pub trait TellsOfMoves<A: ?Sized>: MoveStore {
    fn advance_telling(
        &self,
        activity: &A,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn lead_telling(
        &self,
        activity: &A,
        id: &MoveId,
        at: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}
