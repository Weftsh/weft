//! Where the control plane keeps the moves of apps between servers (decision 0071, `specs/tla/Moves.tla`), beside
//! the placements a move changes: whatever keeps placements keeps moves, under the same lock.

use std::future::Future;

use weft_domain::{Move, MoveEvent, MoveId, ServerId, Timestamp};

use crate::ServerStoreError;

/// Moves, by id.
///
/// - `book` records a booked move only if its app is placed on the server it leaves, no move of that app is in
///   flight, neither server takes part in a move in flight, and its target stands active and is the move's team's.
///   It says whether it did. A booking holds the target's room from then on (`weft_domain::moves::with_bookings`).
/// - `advance` takes one step of the move's table (`weft_domain::moves::TRANSITIONS`) from the phase it is in now,
///   and says whether it could: a compare-and-set, so of a switch and a cancellation one wins. A switch also moves
///   the app's placement to the target in the same step, only while it is still placed on the server it leaves. A
///   cancellation records `why`. Booking is `book`'s alone.
/// - `names_moved` records when the app's names were first seen pointing at the target, once, and says whether it
///   did.
/// - `moving` lists the moves in flight, oldest booking first; `find_move` finds any move, over or not; and
///   `moves_off` every move booked off a server, over or not, newest booking first: the newest says who drains it
///   between two moves, and those that are over which productions it still forwards for.
/// - A server that a move in flight leaves or takes is never retired (`ServerStore::retire`).
pub trait MoveStore: Send + Sync {
    fn book(&self, booking: Move) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn names_moved(
        &self,
        id: &MoveId,
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn moving(&self) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send;

    fn find_move(&self, id: &MoveId) -> impl Future<Output = Result<Option<Move>, ServerStoreError>> + Send;

    fn moves_off(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send;
}
