//! The `TellsOfMoves` contract's cases of a move that is called off (`specs/tla/StepTold.tla`; which drain stops with it
//! is `Cancel`'s in `specs/tla/WhoDrains.tla`). Each looks at the log and the server right after the step, with no call in
//! between: nothing may be left to its caller.

use weft_domain::{Move, MoveCause, MoveEvent, MoveId, MovePhase, Standing};
use weft_ports::{ActivityStore, AlertStore, MoveStore, ServerStore, ServerStoreError, TellsOfMoves, Word};

use super::{at, confirmed, mov, said, staged_for, stands, unwritable, word};
use crate::server_store::{ours, server};
use crate::{HOSTILE, HOSTILE_KEPT, all_at_once};

/// shop staged to leave srv_1 for srv_2 for `cause`, and srv_1 drained since, by a person or the autoscaler.
async fn leaves_drained(store: &(impl ServerStore + MoveStore), cause: MoveCause, by: MoveCause) {
    staged_for(store, cause).await;
    let (active, draining) = (Standing::Active, Standing::Draining);
    let autoscaler = by == MoveCause::Autoscaler;
    assert!(store.stand(&server("srv_1"), active, draining, autoscaler).await.unwrap());
}

/// The move, how srv_1 stands and who drains it.
async fn as_it_is(store: &(impl ServerStore + MoveStore)) -> (Move, Standing, Option<MoveCause>) {
    let all = store.list(&ours()).await.unwrap();
    let srv = all.into_iter().find(|r| r.id == server("srv_1")).unwrap();
    (stands(store).await.0, srv.standing, store.drained_by(&srv.id).await.unwrap())
}

/// Calls the move off at 7, for what srv_2's agent said: `frees` says that srv_1 takes apps again.
async fn cancels<S: TellsOfMoves<A>, A>(
    (store, log): &(S, A),
    frees: &Word,
    stays: &Word,
) -> Result<bool, ServerStoreError> {
    store.cancel_telling(log, &mov(), at(7), Some(HOSTILE), frees, stays).await
}

/// The move called off, with srv_1 left standing as `then`, and `told` alone in the log.
async fn is_called_off<S, A>(both: &(S, A), then: (Standing, Option<MoveCause>), told: &str)
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    assert!(cancels(both, &word(7, "frees"), &word(7, "stays")).await.unwrap());
    assert_eq!(said(&both.1).await, [told]);
    let (moving, standing, by) = as_it_is(&both.0).await;
    let cancelled = (moving.phase, moving.changed_at, moving.why.as_deref());
    assert_eq!(cancelled, (MovePhase::Cancelled, at(7), Some(HOSTILE_KEPT)), "as `advance` cancels it");
    assert_eq!((standing, by), then);
}

/// `StepToldMC.must-fail-split.cfg`, of a step that changes a move and a server.
pub async fn a_cancel_has_its_entry_and_its_drained_server_back_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    leaves_drained(&both.0, MoveCause::Drain, MoveCause::Drain).await;
    is_called_off(both, (Standing::Active, None), "frees").await;
}

pub async fn a_cancel_off_a_server_that_does_not_drain_leaves_it_and_says_so<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged_for(&both.0, MoveCause::Autoscaler).await;
    is_called_off(both, (Standing::Active, None), "stays").await;
}

/// Else the server stays draining with nobody left to stop it.
pub async fn a_cancel_of_the_autoscalers_stops_its_own_drain<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    leaves_drained(&both.0, MoveCause::Autoscaler, MoveCause::Autoscaler).await;
    is_called_off(both, (Standing::Active, None), "frees").await;
}

/// `WhoDrainsMC.must-fail-cancels-any.cfg`.
pub async fn a_cancel_of_the_autoscalers_stops_no_persons_drain<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    leaves_drained(&both.0, MoveCause::Autoscaler, MoveCause::Drain).await;
    is_called_off(both, (Standing::Draining, Some(MoveCause::Drain)), "stays").await;
}

/// One for memory is part of no drain, so a drain that began meanwhile goes on.
pub async fn a_cancel_of_a_move_for_memory_stops_no_drain<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    leaves_drained(&both.0, MoveCause::Memory, MoveCause::Drain).await;
    is_called_off(both, (Standing::Draining, Some(MoveCause::Drain)), "stays").await;
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_cancel_that_is_not_taken_writes_nothing_and_frees_no_server<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    leaves_drained(store, MoveCause::Drain, MoveCause::Drain).await;
    let (untrue, unknown) = (word(8, "untrue"), MoveId::parse("mov_9").unwrap());
    assert!(!store.cancel_telling(log, &unknown, at(8), None, &untrue, &untrue).await.unwrap());
    assert!(store.advance(&mov(), MoveEvent::Switch, at(7), None).await.unwrap());
    let switched = as_it_is(store).await;
    assert_eq!((switched.0.phase, switched.1), (MovePhase::Switched, Standing::Draining));
    assert!(!cancels(both, &untrue, &untrue).await.unwrap(), "switched already");
    assert_eq!(as_it_is(store).await, switched);
    assert!(said(log).await.is_empty());
}

pub async fn of_two_callers_at_once_one_alone_cancels_and_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    leaves_drained(&both.0, MoveCause::Drain, MoveCause::Drain).await;
    let (words, stays) = ([word(7, "first"), word(7, "second")], word(7, "stays"));
    let calls = words.iter().map(async |frees| cancels(both, frees, &stays).await);
    let took: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    assert_eq!(said(&both.1).await, [if took[0] { "first" } else { "second" }]);
}

/// So that the next look finds the move still to be called off, and tells of it.
pub async fn leaves_the_move_and_its_server_when_a_cancels_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    leaves_drained(store, MoveCause::Drain, MoveCause::Drain).await;
    confirmed(log).await;
    let as_it_was = as_it_is(store).await;
    cancels(both, &unwritable(7, "lost"), &word(7, "stays")).await.unwrap_err();
    assert_eq!(as_it_is(store).await, as_it_was, "neither the move nor its server");
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    is_called_off(both, (Standing::Active, None), "frees").await;
}
