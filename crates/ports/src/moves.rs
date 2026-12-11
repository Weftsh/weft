//! Where the control plane keeps the moves of apps between servers (decision 0071, `specs/tla/Moves.tla`), beside
//! the placements a move changes: whatever keeps placements keeps moves, under the same lock.

use std::future::Future;

use weft_domain::{Move, MoveEvent, MoveId, Placement, ServerId, Timestamp};

use crate::ServerStoreError;

/// Moves, by id.
///
/// - `book` records a booked move only if its app is placed on the server it leaves, no move of that app is in
///   flight, neither server takes part in a move in flight, its target stands active and is the move's team's, and
///   no spread of the app runs on its target (`SpreadStore`). It says whether it did. A booking holds the target's
///   room from then on (`weft_domain::moves::with_bookings`).
/// - `advance` takes one step of the move's table (`weft_domain::moves::TRANSITIONS`) from the phase it is in now,
///   and says whether it could: a compare-and-set, so of a switch and a cancellation one wins. A switch also moves
///   the app's placement to the target in the same step, only while it is still placed on the server it leaves. A
///   cancellation records `why`. Booking is `book`'s alone, and ending a move by a failure `fail_over`'s.
/// - `names_moved` records when the app's names were first seen pointing at the target, once, and says whether it
///   did.
/// - `moving` lists the moves in flight, oldest booking first; `find_move` finds any move, over or not; and
///   `moves_off` every move booked off a server, over or not, newest booking first: the newest says who drains it
///   between two moves, and those that are over which productions it still forwards for.
/// - `fail_over` places `app` on `to` at once, with no move, for a server that has failed (decision 0177,
///   `specs/tla/ServerFailover.tla`): only while the app is still placed on the server `app` names, that server is
///   not retired and its agent last called at `cutoff` or before, `to` stands active on the same team and its agent
///   called after `cutoff`, `to` has room for the app beside what is placed on it and the moves booked onto it hold
///   (room for anything while its agent has not said its memory, as placement takes it), and no move of the app
///   holds room (booked or staged). It says whether it did, so of control planes failing over at once each app lands
///   once and no server takes more than it holds. In the same step it ends any move that had switched the app onto
///   the server that failed, as `MoveEvent::Fail` does, recording `why`: ending a move that way is `fail_over`'s
///   alone, so `advance` refuses `Fail` as it refuses `Book`. Spreads (decision 0178): `to`'s room counts what is
///   spread on it as well; a serving spread of the app on `to` becomes its home, ended in the same step, its memory
///   already counted; and a spread of the app on `to` that starts or leaves refuses it, as it runs no revision that
///   serves, or its names are going.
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

    fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}
