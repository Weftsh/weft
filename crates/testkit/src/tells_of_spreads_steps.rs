//! The `TellsOfSpreads` contract's cases of a spread that the autoscaler begins or ends (`specs/tla/StepTold.tla`; what may
//! be spread is `Spreads`'s). Each looks at the log right after the step, with no call in between: nothing may be left to
//! its caller.

use weft_domain::{AgentReport, SpreadEvent, SpreadPhase, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, ServerStore, ServerStoreError, SpreadStore, TellsOfSpreads, Word,
};

use crate::all_at_once;
use crate::server_store::{ours, server};
use crate::spread_store::{CUTOFF, phase, pool, project, spread, spread_of, step};
use crate::tells_of_servers::{confirmed, said, unwritable, word};

/// shop's production spread to `to`, as the autoscaler asks for it.
async fn begins<S: TellsOfSpreads<A>, A>(
    (store, log): &(S, A),
    to: &str,
    told: &Word,
) -> Result<bool, ServerStoreError> {
    let cutoff = Timestamp::from_millis(CUTOFF);
    store.spread_telling(log, spread_of("shop", to, 5), cutoff, told).await
}

/// shop's spread on srv_2 ended, `gone` or `leaves` telling of it.
async fn ends<S: TellsOfSpreads<A>, A>(
    (store, log): &(S, A),
    gone: &Word,
    leaves: &Word,
) -> Result<Option<SpreadPhase>, ServerStoreError> {
    store.end_telling(log, &project("shop"), &server("srv_2"), gone, leaves).await
}

/// `pool`, with shop spread to srv_2 and serving there where `serves` says.
async fn spread_there(store: &(impl ServerStore + SpreadStore), serves: bool) {
    pool(store).await;
    assert!(spread(store, "shop", "srv_2", 5).await);
    assert!(!serves || step(store, "shop", "srv_2", SpreadEvent::Serve).await);
}

/// `StepToldMC.must-fail-split.cfg`.
pub async fn a_spread_that_begins_has_its_entry_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    assert!(begins(both, "srv_2", &word(5, "spreading")).await.unwrap());
    assert_eq!(said(log).await, ["spreading"]);
    assert_eq!(store.spreads().await.unwrap(), [spread_of("shop", "srv_2", 5)], "as `spread` starts it");
}

/// The store alone knows whether the spread serves by then, so it writes the word that holds, and says which.
pub async fn a_spread_that_ends_has_the_entry_that_holds_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_there(store, false).await;
    assert_eq!(ends(both, &word(6, "gone"), &word(6, "leaves")).await, Ok(Some(SpreadPhase::None)));
    assert_eq!(said(log).await, ["gone"]);
    assert!(store.spreads().await.unwrap().is_empty());

    assert!(spread(store, "shop", "srv_2", 7).await);
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    assert_eq!(ends(both, &word(8, "gone"), &word(8, "leaves")).await, Ok(Some(SpreadPhase::Leaving)));
    assert_eq!(said(log).await, ["gone", "leaves"]);
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Leaving);
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_spread_that_may_not_begin_writes_nothing<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_there(store, false).await;
    let small = AgentReport::new("0.1.0", Some(256));
    assert!(store.seen(&server("srv_4"), &ours(), &small, Timestamp::from_millis(100)).await.unwrap());
    let as_it_was = store.spreads().await.unwrap();
    for (to, why) in [("srv_4", "no room"), ("srv_2", "there already"), ("srv_1", "its home")] {
        assert_eq!(begins(both, to, &word(6, "untrue")).await, Ok(false), "{why}");
    }
    assert_eq!(store.spreads().await.unwrap(), as_it_was);
    assert!(said(log).await.is_empty());
}

pub async fn a_spread_that_leaves_already_or_is_not_there_ends_with_no_entry<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let untrue = word(6, "untrue");
    pool(store).await;
    assert_eq!(ends(both, &untrue, &untrue).await, Ok(None), "no spread there");
    assert!(spread(store, "shop", "srv_2", 5).await);
    for event in [SpreadEvent::Serve, SpreadEvent::End] {
        assert!(step(store, "shop", "srv_2", event).await);
    }
    assert_eq!(ends(both, &untrue, &untrue).await, Ok(None), "it leaves already");
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Leaving);
    assert!(said(log).await.is_empty());
}

pub async fn of_two_control_planes_at_once_one_alone_begins_or_ends_a_spread_and_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let planes = [word(5, "first"), word(5, "second")];
    let begun =
        all_at_once(planes.iter().map(async |told| begins(both, "srv_2", told).await).collect()).await;
    let first = begun[0] == Ok(true);
    assert_eq!(begun, [Ok(first), Ok(!first)], "one begins it");
    let began = if first { "first" } else { "second" };
    assert_eq!(said(log).await, [began]);

    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    let ended = all_at_once(planes.iter().map(async |told| ends(both, told, told).await).collect()).await;
    let first = ended[0] == Ok(Some(SpreadPhase::Leaving));
    let took = |took: bool| Ok(took.then_some(SpreadPhase::Leaving));
    assert_eq!(ended, [took(first), took(!first)], "one ends it");
    assert_eq!(said(log).await, [began, if first { "first" } else { "second" }]);
}

/// So that the next look finds it still to begin, and tells of it.
pub async fn a_spread_does_not_begin_when_its_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    confirmed(log).await;
    begins(both, "srv_2", &unwritable(5, "lost")).await.unwrap_err();
    assert!(store.spreads().await.unwrap().is_empty());
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(begins(both, "srv_2", &word(5, "spreading")).await.unwrap());
    assert_eq!(said(log).await, ["spreading"]);
}

/// Only the word that holds has to be one that can be written.
pub async fn a_spread_stays_as_it_was_when_the_word_of_its_end_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_there(store, false).await;
    confirmed(log).await;
    let lost = unwritable(6, "lost");
    ends(both, &lost, &word(6, "leaves")).await.unwrap_err();
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Starting);
    assert!(step(store, "shop", "srv_2", SpreadEvent::Serve).await);
    ends(both, &word(6, "gone"), &lost).await.unwrap_err();
    assert_eq!(phase(store, "shop", "srv_2").await, SpreadPhase::Serving);
    assert!(said(log).await.is_empty(), "no half of a word is kept");
    assert_eq!(ends(both, &lost, &word(7, "leaves")).await, Ok(Some(SpreadPhase::Leaving)));
    assert_eq!(said(log).await, ["leaves"]);
}
