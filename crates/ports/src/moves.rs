//! Where the control plane keeps the moves of apps between servers (decision 0071, `specs/tla/Moves.tla`), beside
//! the placements a move changes: whatever keeps placements keeps moves, under the same lock.

use std::collections::BTreeSet;
use std::future::Future;

use weft_domain::autoscale_even::EvenSeen;
use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, Placement, ProjectId, ServerId, TeamId, Timestamp,
};

use crate::ServerStoreError;

/// Moves, by id.
///
/// - `book` records a booked move only if its app is placed on the server it leaves, no move of that app is in
///   flight, neither server takes part in a move in flight, its target stands active, is the move's team's and is
///   labelled for the app (`Need::for_environment`) as its labels stand then, has room for the `memory_mb` the move
///   holds beside what is taken there (as `ServerStore::place` counts it), that is what the app needs there by what
///   is set aside for it then (`Move::holds_what_it_needs`; more than that, where the move is for memory), and no spread
///   of the app runs on its target (`SpreadStore`). It says whether it did. A booking holds the target's room from then on
///   (`weft_domain::moves::with_bookings`).
/// - `book_drain` books the next move of a drain (decision 1459, `Book` in `specs/tla/WhoDrains.tla`): as `book`, and only
///   while the server it leaves drains for the move's `cause`, judged in the same step. So what was read of the drain
///   before is no promise: one that was stopped or taken over since books nothing more. Where nobody is recorded
///   (`drained_by`), the drain counts as for whatever cause the caller found.
/// - `book_even` books a move that evens two servers out (decision 0246, `specs/tla/Autoscaler.tla`): as `book`, and only
///   while the pool is as `seen` when it was decided, judged in the same step. No move of the team is under way, the
///   app's newest move last changed at `seen.rested_since` or before, and each server of `seen` is the team's, stands
///   active, and has the memory, the memory set aside (by apps, moves that hold room and spreads) and the label for
///   productions it had. So of control planes deciding at once one books, and none books what the pool has gone past.
/// - `cancelled_for_memory` is an app's moves for memory cancelled at `since` or after, the last cancelled first: whose
///   targets the deploy made at `since` passes by (`refused` in `specs/tla/AppMemory.tla`). It goes by when each was
///   cancelled (`changed_at`), not booked. One that `fail_over` ended counts too, since it is stored as cancelled.
/// - `last_move` is an app's newest move, in flight or over: the newest booking. `last_moves` is that of many at once.
/// - `advance` takes one step of the move's table (`weft_domain::moves::TRANSITIONS`) from the phase it is in now,
///   and says whether it could: a compare-and-set, so of a switch and a cancellation one wins. A switch also moves
///   the app's placement to the target in the same step, with the `memory_mb` the move held there set aside, only
///   while it is still placed on the server it leaves. When that is another figure than was set aside, it is from then
///   on also the figure of the deploy that has the say (`FigureStore`), in the same step: else a later look would set
///   the old one aside again, with no look for room (decision 0257). Where nobody has the say, nobody gets it, and
///   with the same figure that deploy keeps its own, which may be less until it is live. A cancellation records
///   `why`. Booking is `book`'s alone, and ending a move by a failure `fail_over`'s.
/// - `names_moved` records when a names pass first left none of the app's names at the server the move leaves, once, and
///   says whether it did. While the DNS provider refuses to take one away from there, no pass asks for it.
/// - `lead` records since when visitors are led to the target, once, and says whether it did: only of a move that is
///   switched or started, so one before its switch, and one that is over, stays as it is.
/// - `moving` lists the moves in flight, oldest booking first; `find_move` finds any move, over or not; and
///   `moves_off` every move booked off a server, over or not, newest booking first: those that are over say which
///   productions it still forwards for.
///   `moving_in` and `last_off` are those of them a server's routing table needs.
/// - `drained_by` says who drains a server, as `ServerStore::stand` recorded it: `Drain` for a person, or `Autoscaler`.
///   `None` of a server that is not draining, that is not there, or whose drain an older control plane began.
/// - `fail_over` places `app` on `to` at once, with no move and with `memory_mb` set aside there, for a server that
///   has failed (decision 0177, `specs/tla/ServerFailover.tla`): only while the app is still placed on the server
///   `app` names with the memory `app` says (else the next pass plans it again), that server is not retired and its
///   agent last called at `cutoff` or before, `to` stands active on the same team and its agent called after
///   `cutoff`, `to` has room for `memory_mb` beside what is placed on it and the moves booked onto it hold (room for
///   anything while its agent has not said its memory, as placement takes it), and no move of the app holds room
///   (booked or staged). It says whether it did, so of control planes failing over at once each app lands once and no
///   server takes more than it holds. Another figure than was set aside is also that of the deploy with the say, as
///   at a switch. In the same step it ends any move that had switched the app onto the server that failed, as
///   `MoveEvent::Fail` does, recording `why`: ending a move that way is `fail_over`'s alone, so `advance` refuses
///   `Fail` as it refuses `Book`. Spreads (decision 0178): `to`'s room counts what is spread on it as well; a serving
///   spread of the app on `to` becomes its home, ended in the same step, its memory counted as free; and a spread of
///   the app on `to` that starts or leaves refuses it, as it runs no revision that serves, or its names are going.
///   A move of the app in flight that the store cannot read, as a later release may leave behind, refuses nothing: no
///   list names it, so nobody can call it off first. It ends in the same step, recording `why`, whichever phase it is in.
///   So does a spread of the app on `to` that the store cannot read, whichever phase it is in.
/// - `unread_on` says which of `servers` a row the store cannot read still holds: a booked or staged move that leaves or
///   takes it, a switched or started move that left it, or a spread on it. No list names such a row, so nobody else can
///   find it. A move that has switched onto a server is not named for that one: the server it left lives, and may
///   forward still for a control plane that reads the move. It ends with its app's failover (`fail_over`).
/// - `end_unread` ends those rows of `server`, which has failed, and says how many: the moves cancelled, recording `why`,
///   their apps staying where they are placed, and the spreads gone. Only while its agent last called at `cutoff` or
///   before, judged in the same step, and never a row that reads, which ends with its own word (`TellsOfMoves`,
///   `TellsOfSpreads`). Nobody has a word for these.
/// - A server that a move in flight leaves or takes is never retired (`ServerStore::retire`).
pub trait MoveStore: Send + Sync {
    fn book(&self, booking: Move) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn book_drain(&self, booking: Move) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn book_even(
        &self,
        booking: Move,
        seen: &EvenSeen,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn last_move(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> impl Future<Output = Result<Option<Move>, ServerStoreError>> + Send;

    fn cancelled_for_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        since: Timestamp,
    ) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send;

    /// The newest move of each app of `projects`, over or not, by project, then production before previews. This reads
    /// each one's `last_move`; a store that can answer in one read does so instead.
    fn last_moves(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send {
        async move {
            let mut last = Vec::new();
            for project in projects.iter().collect::<BTreeSet<_>>() {
                for environment in [EnvTarget::Production, EnvTarget::Preview] {
                    last.extend(self.last_move(project, environment).await?);
                }
            }
            Ok(last)
        }
    }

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

    fn lead(&self, id: &MoveId, at: Timestamp)
    -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn moving(&self) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send;

    /// The moves in flight between `team`'s servers, oldest booking first, for its servers' routing tables (decision
    /// 0162). This reads `moving`; a store that can read only those does so instead.
    fn moving_in(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send {
        async move {
            let mut all = self.moving().await?;
            all.retain(|moving| &moving.team == team);
            Ok(all)
        }
    }

    fn find_move(&self, id: &MoveId) -> impl Future<Output = Result<Option<Move>, ServerStoreError>> + Send;

    fn moves_off(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send;

    fn drained_by(
        &self,
        server: &ServerId,
    ) -> impl Future<Output = Result<Option<MoveCause>, ServerStoreError>> + Send;

    /// The newest move of each of `projects`' productions off each of `servers`, over or not, by server, then project:
    /// what those servers may still forward for. This reads each server's `moves_off`; a store that can read only the
    /// newest does so instead.
    fn last_off(
        &self,
        servers: &[ServerId],
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Move>, ServerStoreError>> + Send {
        async move {
            let mut last = Vec::new();
            for server in servers {
                let mut seen = BTreeSet::new();
                let off = self.moves_off(server).await?;
                last.extend(off.into_iter().filter(|moved| {
                    moved.environment == EnvTarget::Production
                        && projects.contains(&moved.project)
                        && seen.insert(moved.project.clone())
                }));
            }
            last.sort_by(|a, b| a.from.cmp(&b.from).then_with(|| a.project.cmp(&b.project)));
            Ok(last)
        }
    }

    fn unread_on(
        &self,
        servers: &[ServerId],
    ) -> impl Future<Output = Result<Vec<ServerId>, ServerStoreError>> + Send;

    fn end_unread(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> impl Future<Output = Result<u32, ServerStoreError>> + Send;

    fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        memory_mb: u64,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}
