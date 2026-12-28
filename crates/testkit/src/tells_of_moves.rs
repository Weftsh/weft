//! The `TellsOfMoves` contract (`specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_moves_contract!(((servers, activity), guard))`, or `(async make(), run)`, the moves and the
//! activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left to
//! its caller.

use weft_domain::{AgentReport, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, FailedApp, MoveStore, ServerStore, ServerStoreError, TellsOfMoves, Word,
};

use super::move_store::booking;
use super::server_store::{ours, server};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};
use crate::{HOSTILE, HOSTILE_KEPT, all_at_once};

#[path = "tells_of_moves_cancel.rs"]
mod cancel;
pub use cancel::*;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn mov() -> MoveId {
    MoveId::parse("mov_1").unwrap()
}

/// shop on srv_1, staged to move to srv_2.
async fn staged(store: &(impl ServerStore + MoveStore)) {
    staged_for(store, MoveCause::Drain).await;
}

/// The same, of a move for `cause`: one for memory brings more of it, to a server whose agent takes figures.
async fn staged_for(store: &(impl ServerStore + MoveStore), cause: MoveCause) {
    let (takes_memory, memory_mb) = if cause == MoveCause::Memory { (true, 1024) } else { (false, 512) };
    let moving = Move { cause, memory_mb, ..booking("mov_1", "shop", "srv_1", "srv_2", 5) };
    for id in [&moving.from, &moving.to] {
        let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", Some(4096)) };
        assert!(store.seen(id, &ours(), &report, at(1)).await.unwrap());
    }
    let (project, environment) = (moving.project.clone(), moving.environment);
    let home = Placement { project, environment, server: server("srv_1"), memory_mb: 512, placed_at: at(2) };
    store.place(home).await.unwrap().unwrap();
    assert!(store.book(moving).await.unwrap());
    assert!(store.advance(&mov(), MoveEvent::Stage, at(6), None).await.unwrap());
}

/// The move, and where its app is placed.
async fn stands(store: &(impl ServerStore + MoveStore)) -> (Move, weft_domain::ServerId) {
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

/// shop on srv_2 by a move that has switched, and whose visitors are not led there yet.
async fn switched(store: &(impl ServerStore + MoveStore)) {
    staged(store).await;
    assert!(store.advance(&mov(), MoveEvent::Switch, at(7), None).await.unwrap());
}

/// `StepToldMC.must-fail-split.cfg`, of the step that leads a move's visitors.
pub async fn a_lead_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    switched(store).await;
    let (before, home) = stands(store).await;
    assert!(store.lead_telling(log, &mov(), at(8), &word(8, "led")).await.unwrap());
    assert_eq!(said(log).await, ["led"]);
    let led = Move { led_at: Some(at(8)), ..before };
    assert_eq!(stands(store).await, (led, home), "all that `lead` does, and no more");
}

/// `StepToldMC.must-fail-blind.cfg`, by the rules of `MoveStore::lead`.
pub async fn a_lead_that_is_not_taken_writes_nothing<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let refused = async |id: &str, why: &str| {
        let id = MoveId::parse(id).unwrap();
        assert!(!store.lead_telling(log, &id, at(9), &word(9, why)).await.unwrap(), "{why}");
        assert!(said(log).await.is_empty(), "{why}");
    };
    staged(store).await;
    refused("mov_9", "no such move").await;
    refused("mov_1", "before its switch").await;
    assert_eq!(stands(store).await.0.led_at, None);
    assert!(store.advance(&mov(), MoveEvent::Switch, at(7), None).await.unwrap());
    assert!(store.lead(&mov(), at(8)).await.unwrap());
    refused("mov_1", "led already").await;
    assert_eq!(stands(store).await.0.led_at, Some(at(8)), "the first time is kept");
}

pub async fn a_move_that_is_over_is_not_led_and_writes_nothing<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    switched(store).await;
    for event in [MoveEvent::Start, MoveEvent::End] {
        assert!(store.advance(&mov(), event, at(8), None).await.unwrap());
    }
    assert!(!store.lead_telling(log, &mov(), at(9), &word(9, "over")).await.unwrap());
    assert!(said(log).await.is_empty());
    assert_eq!(stands(store).await.0.led_at, None);
}

pub async fn of_two_callers_at_once_one_alone_leads_and_tells<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    switched(store).await;
    let words = [word(8, "first"), word(9, "second")];
    let calls = words.iter().map(async |word| store.lead_telling(log, &mov(), word.entry.at, word).await);
    let led: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(led.iter().filter(|led| **led).count(), 1, "{led:?}");
    let one = if led[0] { &words[0] } else { &words[1] };
    assert_eq!(said(log).await, [one.entry.what.as_str()]);
    assert_eq!(stands(store).await.0.led_at, Some(one.entry.at), "by the one that told");
}

/// So that the next look finds the move still waiting to be led, and tells of it.
pub async fn leaves_the_move_not_led_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    switched(store).await;
    confirmed(log).await;
    let as_it_was = stands(store).await;
    store.lead_telling(log, &mov(), at(8), &unwritable(8, "lost")).await.unwrap_err();
    assert_eq!(stands(store).await, as_it_was);
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(store.lead_telling(log, &mov(), at(9), &word(9, "told")).await.unwrap());
    assert_eq!(said(log).await, ["told"]);
    assert_eq!(stands(store).await.0.led_at, Some(at(9)));
}

/// shop on srv_2 by a move that has switched, srv_2 then quiet since 1, and srv_3 calling at 100 with 4096 MB.
async fn caught(store: &(impl ServerStore + MoveStore)) -> Placement {
    switched(store).await;
    let report = AgentReport::new("0.1.0", Some(4096));
    assert!(store.seen(&server("srv_3"), &ours(), &report, at(100)).await.unwrap());
    store.placements().await.unwrap().remove(0)
}

/// `app` failed over to srv_3 at 101 with `memory_mb`, by a control plane that read `stopped` as the move it ends, for
/// what srv_2's router said.
async fn fails_over<S: TellsOfMoves<A>, A>(
    (store, log): &(S, A),
    (app, memory_mb): (&Placement, u64),
    word: &Word,
    stopped: Option<(&str, &Word)>,
) -> Result<bool, ServerStoreError> {
    let (to, now) = (server("srv_3"), at(101));
    let failed = FailedApp { app, to: &to, memory_mb, cutoff: at(50), now, why: HOSTILE };
    let stopped = stopped.map(|(id, word)| (MoveId::parse(id).unwrap(), word));
    store.fail_over_telling(log, failed, word, stopped.as_ref().map(|(id, word)| (id, *word))).await
}

/// `StepToldMC.must-fail-split.cfg`, of the step with two entries.
pub async fn a_failover_that_ends_a_move_has_both_entries_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    let (started, stopped) = (word(101, "shop started"), word(101, "its move stopped"));
    assert!(fails_over(both, (&shop, 512), &started, Some(("mov_1", &stopped))).await.unwrap());
    assert_eq!(said(log).await, ["its move stopped", "shop started"], "the move first");
    let (moving, home) = stands(store).await;
    let ended = (moving.phase, moving.changed_at, moving.why.as_deref());
    assert_eq!((ended, home), ((MovePhase::Cancelled, at(101), Some(HOSTILE_KEPT)), server("srv_3")));
}

pub async fn a_failover_that_ends_no_move_writes_the_apps_entry_alone<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    for event in [MoveEvent::Start, MoveEvent::End] {
        assert!(store.advance(&mov(), event, at(9), None).await.unwrap());
    }
    let (done, _) = stands(store).await;
    let (started, stopped) = (word(101, "shop started"), word(101, "its move stopped"));
    assert!(fails_over(both, (&shop, 512), &started, Some(("mov_1", &stopped))).await.unwrap());
    assert_eq!(said(log).await, ["shop started"], "the move was over by itself");
    assert_eq!(stands(store).await, (done, server("srv_3")));
}

/// `StepToldMC.must-fail-blind.cfg`, by the rules of `MoveStore::fail_over`; and a move nobody read, which would end
/// with nobody told.
pub async fn a_failover_that_is_not_taken_writes_nothing<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    let as_it_was = stands(store).await;
    let elsewhere = Placement { server: server("srv_1"), ..shop.clone() };
    let word = word(101, "untrue");
    let refused = async |app: &Placement, memory_mb: u64, stopped: Option<&str>, why: &str| {
        let took = fails_over(both, (app, memory_mb), &word, stopped.map(|id| (id, &word))).await;
        assert!(!took.unwrap(), "{why}");
        assert!(said(log).await.is_empty(), "{why}");
        assert_eq!(stands(store).await, as_it_was, "{why}");
    };
    refused(&shop, 8192, Some("mov_1"), "no room on srv_3").await;
    refused(&elsewhere, 512, Some("mov_1"), "shop is not on srv_1").await;
    refused(&shop, 512, None, "it would end mov_1, which has no word").await;
    refused(&shop, 512, Some("mov_9"), "the word is another move's").await;
    let report = AgentReport::new("0.1.0", Some(4096));
    assert!(store.seen(&server("srv_2"), &ours(), &report, at(60)).await.unwrap());
    refused(&shop, 512, Some("mov_1"), "srv_2 has called again").await;
}

pub async fn of_two_control_planes_failing_over_at_once_one_alone_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = caught(&both.0).await;
    let words = [word(101, "first"), word(101, "second")];
    let calls =
        words.iter().map(async |word| fails_over(both, (&shop, 512), word, Some(("mov_1", word))).await);
    let took: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    let one = if took[0] { "first" } else { "second" };
    assert_eq!(said(&both.1).await, [one, one], "of the move and of the app");
}

/// So that the next pass finds the app still to be started elsewhere, and tells of it.
pub async fn an_app_stays_when_a_word_of_its_failover_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    confirmed(log).await;
    let as_it_was = stands(store).await;
    let (mut told, lost) = (word(101, "told"), unwritable(101, "lost"));
    for (started, stopped) in [(&lost, &told), (&told, &lost)] {
        fails_over(both, (&shop, 512), started, Some(("mov_1", stopped))).await.unwrap_err();
        assert_eq!(stands(store).await, as_it_was, "neither the move nor its app's place");
        assert!(said(log).await.is_empty(), "nor the word that could be written");
    }
    told.entry.why = HOSTILE.to_owned();
    assert!(fails_over(both, (&shop, 512), &told, Some(("mov_1", &told))).await.unwrap());
    assert_eq!(said(log).await, ["told", "told"]);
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
            an_entry_is_written_without_the_nuls_in_it,
            a_lead_has_its_entry_right_after_it,
            a_lead_that_is_not_taken_writes_nothing,
            a_move_that_is_over_is_not_led_and_writes_nothing,
            of_two_callers_at_once_one_alone_leads_and_tells,
            leaves_the_move_not_led_when_the_word_cannot_be_written,
            a_failover_that_ends_a_move_has_both_entries_right_after_it,
            a_failover_that_ends_no_move_writes_the_apps_entry_alone,
            a_failover_that_is_not_taken_writes_nothing,
            of_two_control_planes_failing_over_at_once_one_alone_tells,
            an_app_stays_when_a_word_of_its_failover_cannot_be_written,
            a_cancel_has_its_entry_and_its_drained_server_back_right_after_it,
            a_cancel_off_a_server_that_does_not_drain_leaves_it_and_says_so,
            a_cancel_of_the_autoscalers_stops_its_own_drain,
            a_cancel_of_the_autoscalers_stops_no_persons_drain,
            a_cancel_of_a_move_for_memory_stops_no_drain,
            a_cancel_that_is_not_taken_writes_nothing_and_frees_no_server,
            of_two_callers_at_once_one_alone_cancels_and_tells,
            leaves_the_move_and_its_server_when_a_cancels_word_cannot_be_written);
    };
}
