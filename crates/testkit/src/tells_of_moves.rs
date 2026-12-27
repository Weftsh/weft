//! The `TellsOfMoves` contract (`specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_moves_contract!(((servers, activity), guard))`, or `(async make(), run)`, the moves and the
//! activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left to
//! its caller.

use weft_domain::{Move, MoveEvent, MoveId, MovePhase, Placement, ServerId, Timestamp};
use weft_ports::{ActivityStore, AlertStore, MoveStore, ServerStore, TellsOfMoves, Word};

use super::move_store::booking;
use super::server_store::{ours, server};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};
use crate::{HOSTILE, HOSTILE_KEPT, all_at_once};

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn mov() -> MoveId {
    MoveId::parse("mov_1").unwrap()
}

/// shop on srv_1, staged to move to srv_2.
async fn staged(store: &(impl ServerStore + MoveStore)) {
    let moving = booking("mov_1", "shop", "srv_1", "srv_2", 5);
    for id in [&moving.from, &moving.to] {
        let report = weft_domain::AgentReport::new("0.1.0", Some(4096));
        assert!(store.seen(id, &ours(), &report, at(1)).await.unwrap());
    }
    let (project, environment) = (moving.project.clone(), moving.environment);
    let home = Placement { project, environment, server: server("srv_1"), memory_mb: 512, placed_at: at(2) };
    store.place(home).await.unwrap().unwrap();
    assert!(store.book(moving).await.unwrap());
    assert!(store.advance(&mov(), MoveEvent::Stage, at(6), None).await.unwrap());
}

/// The move, and where its app is placed.
async fn stands(store: &(impl ServerStore + MoveStore)) -> (Move, ServerId) {
    let placed = store.placements().await.unwrap().remove(0);
    (store.find_move(&mov()).await.unwrap().unwrap(), placed.server)
}

/// `StepToldMC.must-fail-split.cfg`.
pub async fn a_step_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged(store).await;
    confirmed(log).await;
    let switched = Word::mailed(entry(7, "shop moved"));
    assert!(store.advance_telling(log, &mov(), MoveEvent::Switch, at(7), None, &switched).await.unwrap());
    assert_eq!(said(log).await, ["shop moved"]);
    assert_eq!(mailed_by(log, 7).await, ["shop moved"], "and its mail");
    let (moving, home) = stands(store).await;
    assert_eq!((moving.phase, moving.changed_at), (MovePhase::Switched, at(7)));
    assert_eq!(home, server("srv_2"), "all that the step does without a word");
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_step_that_is_not_taken_writes_nothing<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged(store).await;
    let as_it_was = stands(store).await;
    let refused = [
        ("mov_1", MoveEvent::Stage, "taken already"),
        ("mov_1", MoveEvent::End, "not from here"),
        ("mov_1", MoveEvent::Fail, "a failover's alone"),
        ("mov_9", MoveEvent::Switch, "no such move"),
    ];
    for (id, event, why) in refused {
        let id = MoveId::parse(id).unwrap();
        let took = store.advance_telling(log, &id, event, at(8), Some(why), &word(8, why)).await.unwrap();
        assert!(!took, "{why}");
    }
    assert!(said(log).await.is_empty());
    assert_eq!(stands(store).await, as_it_was);
}

pub async fn of_two_callers_at_once_one_alone_takes_the_step_and_tells<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged(store).await;
    let words = [word(7, "first"), word(7, "second")];
    let calls = words.iter().map(async |word| {
        store.advance_telling(log, &mov(), MoveEvent::Cancel, at(7), Some(&word.entry.what), word).await
    });
    let took: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    let told = said(log).await;
    assert_eq!(told, [if took[0] { "first" } else { "second" }]);
    assert_eq!(stands(store).await.0.why.as_ref(), told.first(), "by the one that took it");
}

/// So that the next look finds the step still to be taken, and tells of it.
pub async fn leaves_the_move_as_it_was_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged(store).await;
    confirmed(log).await;
    let as_it_was = stands(store).await;
    let step = async |ms, word: &Word| {
        store.advance_telling(log, &mov(), MoveEvent::Switch, at(ms), None, word).await
    };
    step(7, &unwritable(7, "lost")).await.unwrap_err();
    assert_eq!(stands(store).await, as_it_was, "neither the move nor its app's place");
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(step(8, &word(8, "told")).await.unwrap());
    assert_eq!(said(log).await, ["told"]);
    assert_eq!(stands(store).await.0.phase, MovePhase::Switched);
}

/// A move is also called off for what a server's agent said, and is not to get stuck on it.
pub async fn an_entry_is_written_without_the_nuls_in_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    staged(store).await;
    let mut hostile = word(7, HOSTILE);
    hostile.entry.why = HOSTILE.to_owned();
    let (id, event) = (mov(), MoveEvent::Cancel);
    assert!(store.advance_telling(log, &id, event, at(7), Some(HOSTILE), &hostile).await.unwrap());
    let entries = log.recent(&ours(), 9).await.unwrap();
    let kept: Vec<_> = entries.iter().map(|entry| (entry.what.as_str(), entry.why.as_str())).collect();
    assert_eq!(kept, [(HOSTILE_KEPT, HOSTILE_KEPT)]);
    assert_eq!(stands(store).await.0.why.as_deref(), Some(HOSTILE_KEPT));
}

#[macro_export]
macro_rules! tells_of_moves_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_moves_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_moves_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_moves_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_moves_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_moves_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_moves; $($how)+;
            a_step_has_its_entry_right_after_it,
            a_step_that_is_not_taken_writes_nothing,
            of_two_callers_at_once_one_alone_takes_the_step_and_tells,
            leaves_the_move_as_it_was_when_the_word_cannot_be_written,
            an_entry_is_written_without_the_nuls_in_it);
    };
}
