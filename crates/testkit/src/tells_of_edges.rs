//! The `TellsOfEdges` contract (decision 0086, `specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_edges_contract!(((servers, activity), guard))`, or `(async make(), run)`, the edges and the
//! activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left to
//! its caller.

use weft_domain::{EdgeRecord, Standing, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, EdgeStore, EdgeWritten, ServerStore, ServerStoreError, TellsOfEdges, Word,
};

use super::edge_store::{called_in, edge, written};
use super::server_store::{ours, server};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};
use crate::all_at_once;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// The team's edge as it starts, at revision 1: srv_1 holds the address and srv_2 stands by, with srv_3 beside them.
async fn started(store: &(impl ServerStore + EdgeStore)) -> EdgeRecord {
    for id in ["srv_1", "srv_2", "srv_3"] {
        called_in(store, id, &ours()).await;
    }
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap())
}

async fn stands(store: &impl EdgeStore) -> EdgeRecord {
    store.edge(&ours()).await.unwrap().unwrap()
}

/// srv_2 takes the address and srv_3 stands by, where the edge is at `revision`.
async fn choose<S: TellsOfEdges<A>, A>(
    (store, log): &(S, A),
    revision: u64,
    word: &Word,
) -> Result<EdgeWritten, ServerStoreError> {
    let (two, three) = (server("srv_2"), server("srv_3"));
    store.choose_edge_telling(log, &ours(), revision, Some(&two), Some(&three), word).await
}

/// The edge turned off at 50, where it is at `revision`.
async fn end<S: TellsOfEdges<A>, A>(
    (store, log): &(S, A),
    revision: u64,
    word: &Word,
) -> Result<EdgeWritten, ServerStoreError> {
    store.end_edge_telling(log, &ours(), revision, at(50), word).await
}

/// `StepToldMC.must-fail-split.cfg`.
pub async fn a_choice_has_its_entry_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let before = started(store).await;
    confirmed(log).await;
    let chosen = written(choose(both, 1, &Word::mailed(entry(7, "moved"))).await.unwrap());
    assert_eq!(said(log).await, ["moved"]);
    assert_eq!(mailed_by(log, 7).await, ["moved"], "and its mail");
    let (holder, standby) = (Some(server("srv_2")), Some(server("srv_3")));
    assert_eq!(chosen, EdgeRecord { holder, standby, revision: 2, ..before }, "all that `choose_edge` does");
    assert_eq!(stands(store).await, chosen);
}

/// `StepToldMC.must-fail-split.cfg`, of an edge turned off.
pub async fn an_end_has_its_entry_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let before = started(store).await;
    let ended = written(end(both, 1, &word(50, "off")).await.unwrap());
    assert_eq!(said(log).await, ["off"]);
    assert_eq!(ended, EdgeRecord { ending: Some(at(50)), revision: 2, ..before }, "all that `end_edge` does");
    assert_eq!(stands(store).await, ended);
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_choice_that_is_refused_writes_nothing<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    assert_eq!(choose(both, 1, &word(7, "no edge")).await.unwrap(), EdgeWritten::Stale);
    let before = started(store).await;
    assert_eq!(choose(both, 2, &word(7, "not as it was read")).await.unwrap(), EdgeWritten::Stale);
    assert!(store.stand(&server("srv_3"), Standing::Active, Standing::Draining, false).await.unwrap());
    let draining = choose(both, 1, &word(7, "draining")).await.unwrap();
    assert_eq!(draining, EdgeWritten::NotActive(server("srv_3")));
    assert!(said(log).await.is_empty());
    assert_eq!(stands(store).await, before);
}

/// `StepToldMC.must-fail-blind.cfg`, of an edge turned off, and of a choice that comes after it.
pub async fn an_end_that_is_refused_writes_nothing<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    assert_eq!(end(both, 1, &word(50, "no edge")).await.unwrap(), EdgeWritten::Stale);
    started(store).await;
    let ended = written(store.end_edge(&ours(), 1, at(40)).await.unwrap());
    assert_eq!(end(both, 1, &word(50, "not as it was read")).await.unwrap(), EdgeWritten::Stale);
    assert_eq!(choose(both, 2, &word(50, "off already")).await.unwrap(), EdgeWritten::Stale);
    assert!(said(log).await.is_empty());
    assert_eq!(stands(store).await, ended);
}

pub async fn of_two_callers_at_once_one_alone_changes_the_edge_and_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    started(store).await;
    let one_took = |outcomes: Vec<Result<EdgeWritten, ServerStoreError>>| {
        let done = |outcome: Result<EdgeWritten, _>| matches!(outcome.unwrap(), EdgeWritten::Done(_));
        let took: Vec<bool> = outcomes.into_iter().map(done).collect();
        assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
        took[0]
    };
    let words = [word(7, "first"), word(7, "second")];
    let calls = words.iter().map(async |word| choose(both, 1, word).await);
    let chose = if one_took(all_at_once(calls.collect()).await) { "first" } else { "second" };
    assert_eq!(said(log).await, [chose]);
    assert_eq!(stands(store).await.revision, 2);
    let calls = words.iter().map(async |word| end(both, 2, word).await);
    let ended = if one_took(all_at_once(calls.collect()).await) { "first" } else { "second" };
    assert_eq!(said(log).await, [chose, ended]);
    assert_eq!(stands(store).await.revision, 3);
}

/// So that the next look finds the change still to be made, and tells of it.
pub async fn leaves_the_edge_as_it_was_when_the_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let before = started(store).await;
    confirmed(log).await;
    choose(both, 1, &unwritable(7, "lost")).await.unwrap_err();
    end(both, 1, &unwritable(7, "lost")).await.unwrap_err();
    assert_eq!(stands(store).await, before, "its revision too");
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    written(choose(both, 1, &word(8, "moved")).await.unwrap());
    written(end(both, 2, &word(50, "off")).await.unwrap());
    assert_eq!(said(log).await, ["moved", "off"]);
}

/// The edge started and turned off at 50, at revision 2, whose address is kept as long as a name leads there.
async fn kept(store: &(impl ServerStore + EdgeStore)) -> EdgeRecord {
    started(store).await;
    written(store.end_edge(&ours(), 1, at(50)).await.unwrap())
}

/// The team told at 60 that the address of the edge read as `read` is kept: whether this call did.
async fn keep<S: TellsOfEdges<A>, A>(
    (store, log): &(S, A),
    read: &EdgeRecord,
    word: &Word,
) -> Result<bool, ServerStoreError> {
    store.edge_kept_telling(log, read, at(60), word).await
}

/// `StepToldMC.must-fail-split.cfg`, of an address that is kept.
pub async fn an_address_kept_has_its_entry_right_after_it_and_once<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let ended = kept(store).await;
    confirmed(log).await;
    assert!(keep(both, &ended, &Word::mailed(entry(60, "kept"))).await.unwrap());
    assert_eq!(said(log).await, ["kept"]);
    assert_eq!(mailed_by(log, 60).await, ["kept"], "and its mail");
    assert_eq!(stands(store).await, ended, "at the revision it was");
    assert!(!keep(both, &ended, &Word::mailed(entry(70, "again"))).await.unwrap(), "once");
    assert_eq!(said(log).await, ["kept"]);
    assert!(mailed_by(log, 70).await.is_empty(), "nor is it mailed again");
}

/// `StepToldMC.must-fail-blind.cfg`, of an address that is kept.
pub async fn an_address_that_is_not_kept_tells_nobody<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let nobody = async |read: &EdgeRecord, why: &str| {
        assert!(!keep(both, read, &word(60, why)).await.unwrap(), "{why}");
        assert!(said(log).await.is_empty(), "{why}");
    };
    nobody(&edge(&ours(), "srv_1", "srv_2"), "no edge").await;
    let on = started(store).await;
    nobody(&on, "on").await;
    let ended = written(store.end_edge(&ours(), 1, at(50)).await.unwrap());
    nobody(&on, "read before it was turned off").await;
    nobody(&EdgeRecord { revision: 3, ..ended.clone() }, "another revision").await;
    nobody(&EdgeRecord { address_id: "4712".into(), ..ended.clone() }, "another address").await;
    assert!(store.edge_names_left(&ended, at(55)).await.unwrap());
    nobody(&ended, "its names left since it was read").await;
    nobody(&stands(store).await, "its names have left").await;
}

pub async fn of_two_callers_at_once_one_alone_tells_that_an_address_is_kept<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let ended = kept(store).await;
    let words = [word(60, "first"), word(60, "second")];
    let calls = words.iter().map(async |word| keep(both, &ended, word).await.unwrap());
    let told = match all_at_once(calls.collect()).await[..] {
        [true, false] => "first",
        [false, true] => "second",
        ref told => panic!("one alone tells: {told:?}"),
    };
    assert_eq!(said(log).await, [told]);
}

/// So that the next call tells.
pub async fn an_address_is_not_marked_when_the_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let ended = kept(store).await;
    confirmed(log).await;
    keep(both, &ended, &unwritable(60, "lost")).await.unwrap_err();
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(keep(both, &ended, &word(70, "kept")).await.unwrap(), "nothing was marked");
    assert_eq!(said(log).await, ["kept"]);
}

pub async fn an_edge_turned_on_anew_can_be_told_of_again<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfEdges<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let first = kept(store).await;
    assert!(keep(both, &first, &word(60, "kept")).await.unwrap());
    assert!(store.forget_edge(&ours(), 2).await.unwrap());
    written(store.start_edge(&edge(&ours(), "srv_1", "srv_2")).await.unwrap());
    let second = written(store.end_edge(&ours(), 1, at(80)).await.unwrap());
    assert!(keep(both, &second, &word(90, "kept anew")).await.unwrap());
    assert_eq!(said(log).await, ["kept", "kept anew"]);
}

#[macro_export]
macro_rules! tells_of_edges_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_edges_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_edges_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_edges_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_edges_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_edges_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_edges; $($how)+;
            a_choice_has_its_entry_right_after_it,
            an_end_has_its_entry_right_after_it,
            a_choice_that_is_refused_writes_nothing,
            an_end_that_is_refused_writes_nothing,
            of_two_callers_at_once_one_alone_changes_the_edge_and_tells,
            leaves_the_edge_as_it_was_when_the_word_cannot_be_written,
            an_address_kept_has_its_entry_right_after_it_and_once,
            an_address_that_is_not_kept_tells_nobody,
            of_two_callers_at_once_one_alone_tells_that_an_address_is_kept,
            an_address_is_not_marked_when_the_word_cannot_be_written,
            an_edge_turned_on_anew_can_be_told_of_again);
    };
}
