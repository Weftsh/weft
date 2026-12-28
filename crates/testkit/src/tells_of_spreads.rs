//! The contract of what a team is told of its productions' spreads: as a deploy's memory ends them (decisions 0178 and
//! 1028, `specs/tla/SpreadEnded.tla`), and as a failover drops them and the autoscaler begins and ends them
//! (`TellsOfSpreads`, `specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_spreads_contract!(((servers, activity), guard))`, or `(async make(), run)`, the servers and
//! the activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left
//! to its caller.

use std::collections::BTreeMap;

use weft_domain::{NotHanded, ProjectId, Spread, SpreadPhase, SpreadStep, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, MoveStore, ServerStore, ServerStoreError, SpreadStore, TellsOfSpreads, Word,
};

use super::server_store::server;
use super::spread_store::{has, on, pool, serves_on, shop_with, spread, wants_on};
use super::tells_of_servers::{confirmed, said, unwritable, word};
use crate::all_at_once;

#[path = "tells_of_spreads_steps.rs"]
mod steps;
pub use steps::*;

/// What a team is told of a spread that ends, and of no other.
fn of_an_end(step: &SpreadStep) -> Option<Word> {
    let SpreadStep::Ends { server, .. } = step else { return None };
    Some(word(5, &format!("shop left {server}")))
}

/// shop on srv_1 with 512, serving on srv_2 and srv_4, which have no room for 2048 of it, and on srv_3, which has.
async fn served_by_four(store: &(impl ServerStore + SpreadStore)) {
    shop_with(store, 512).await;
    for (id, memory_mb) in [("srv_2", 2047), ("srv_3", 2048), ("srv_4", 1024)] {
        serves_on(store, id, memory_mb, true).await;
    }
}

/// `SpreadEndedMC.must-fail-claimed.cfg` and `must-fail-returned`; and `must-fail-asked`, as a claim that failed after it
/// is made again.
pub async fn a_hand_out_writes_what_is_told_of_each_spread_it_ends_once<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore,
    A: ActivityStore + AlertStore,
{
    served_by_four(store).await;
    let wants = wants_on("srv_1", 5, "2048");
    let handed = store.hand_memory(&wants, &of_an_end).await.unwrap().unwrap();
    assert_eq!(said(log).await, ["shop left srv_2", "shop left srv_4"]);
    assert_eq!(handed.spreads.len(), 3, "srv_3's got as much as the home, of which nobody is told");
    let again = store.hand_memory(&wants, &of_an_end).await.unwrap().unwrap();
    assert_eq!((again.memory_mb, again.spreads), (2048, vec![]));
    assert_eq!(said(log).await.len(), 2, "once");
}

pub async fn a_hand_out_refused_or_that_ends_no_spread_writes_nothing<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore,
    A: ActivityStore + AlertStore,
{
    served_by_four(store).await;
    let hands = async |on: &str, figure: &str| {
        let handed = store.hand_memory(&wants_on(on, 5, figure), &of_an_end).await.unwrap();
        handed.map(|handed| handed.memory_mb)
    };
    assert_eq!(hands("srv_1", "4097").await, Err(NotHanded::NoRoom { room_mb: 4096 }));
    assert_eq!(hands("srv_2", "2048").await, Err(NotHanded::NotThere), "a spread is handed no deploy");
    assert_eq!(hands("srv_1", "1024").await, Ok(1024), "each has the room");
    assert!(said(log).await.is_empty());
}

/// So that the next claim ends them, and tells of it.
pub async fn ends_no_spread_when_what_is_told_of_one_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore,
    A: ActivityStore + AlertStore,
{
    served_by_four(store).await;
    confirmed(log).await;
    let (as_it_was, wants) = (has(store).await, wants_on("srv_1", 5, "2048"));
    let last_unwritable = |step: &SpreadStep| match step {
        SpreadStep::Ends { server, .. } if server.as_str() == "srv_4" => Some(unwritable(5, "lost")),
        other => of_an_end(other),
    };
    store.hand_memory(&wants, &last_unwritable).await.unwrap_err();
    assert_eq!(has(store).await, as_it_was);
    assert!(said(log).await.is_empty(), "nor is srv_2's told");
    assert!(store.says_of(std::slice::from_ref(&wants.project)).await.unwrap().is_empty());

    store.hand_memory(&wants, &of_an_end).await.unwrap().unwrap();
    assert_eq!(said(log).await, ["shop left srv_2", "shop left srv_4"]);
    let left = |id: &str| on(id, SpreadPhase::Leaving, 512);
    let serving = on("srv_3", SpreadPhase::Serving, 2048);
    assert_eq!(has(store).await, (2048, vec![left("srv_2"), serving, left("srv_4")]));
}

/// When the agents of `pool` last called.
const CALLED: u64 = 100;

/// shop and blog on srv_2 and shop on srv_3, spread in that order, their servers last heard from at `CALLED`.
async fn spread_on_two(store: &(impl ServerStore + SpreadStore)) {
    pool(store).await;
    for (name, to, ms) in [("shop", "srv_2", 5), ("blog", "srv_2", 6), ("shop", "srv_3", 7)] {
        assert!(spread(store, name, to, ms).await);
    }
}

fn words<const N: usize>(told: [(&str, Word); N]) -> BTreeMap<ProjectId, Word> {
    told.into_iter().map(|(name, word)| (ProjectId::parse(name).unwrap(), word)).collect()
}

/// `each` spread as "shop on srv_2".
fn named(each: &[Spread]) -> Vec<String> {
    each.iter().map(|spread| format!("{} on {}", spread.project, spread.server)).collect()
}

/// What `told` drops from srv_2, whose agent is quiet when it last called at `cutoff` or before.
async fn drops<S, A>(
    (store, log): &(S, A),
    cutoff: u64,
    told: &BTreeMap<ProjectId, Word>,
) -> Result<Vec<String>, ServerStoreError>
where
    S: TellsOfSpreads<A>,
{
    let cutoff = Timestamp::from_millis(cutoff);
    Ok(named(&store.drop_on_telling(log, &server("srv_2"), cutoff, told).await?))
}

/// `StepToldMC.must-fail-split.cfg`.
pub async fn each_spread_dropped_has_its_entry_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_on_two(store).await;
    let told = words([("blog", word(200, "blog gone")), ("shop", word(200, "shop gone"))]);
    assert_eq!(drops(both, CALLED, &told).await.unwrap(), ["shop on srv_2", "blog on srv_2"]);
    assert_eq!(said(log).await, ["shop gone", "blog gone"]);
    assert_eq!(named(&store.spreads().await.unwrap()), ["shop on srv_3"], "another server's stays");
}

/// Nothing is dropped untold, and nothing told that was not dropped (`StepToldMC.must-fail-blind.cfg`).
pub async fn a_spread_with_no_word_stays_and_the_word_of_one_that_is_gone_is_not_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_on_two(store).await;
    let docs = ("docs", word(200, "docs gone"));
    let shop = words([docs.clone(), ("shop", word(200, "shop gone"))]);
    assert_eq!(drops(both, CALLED, &shop).await.unwrap(), ["shop on srv_2"]);
    assert_eq!(named(&store.spreads().await.unwrap()), ["blog on srv_2", "shop on srv_3"]);
    let all = words([docs, ("shop", word(201, "again")), ("blog", word(201, "blog gone"))]);
    assert_eq!(drops(both, CALLED, &all).await.unwrap(), ["blog on srv_2"], "the next pass finds it");
    assert_eq!(said(log).await, ["shop gone", "blog gone"]);
}

pub async fn a_server_that_called_since_the_cutoff_loses_no_spread_and_nothing_is_told<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_on_two(store).await;
    let as_it_was = store.spreads().await.unwrap();
    let told = words([("shop", word(200, "shop gone")), ("blog", word(200, "blog gone"))]);
    assert!(drops(both, CALLED - 1, &told).await.unwrap().is_empty());
    assert_eq!(store.spreads().await.unwrap(), as_it_was);
    assert!(said(log).await.is_empty());
}

pub async fn of_two_control_planes_dropping_at_once_one_alone_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_on_two(store).await;
    let planes =
        ["first", "second"].map(|plane| words([("shop", word(200, plane)), ("blog", word(200, plane))]));
    let calls = planes.iter().map(async |told| drops(both, CALLED, told).await.unwrap().len());
    let dropped = all_at_once(calls.collect()).await;
    let told = match dropped[..] {
        [2, 0] => "first",
        [0, 2] => "second",
        _ => panic!("one drops both: {dropped:?}"),
    };
    assert_eq!(said(log).await, [told, told]);
}

/// So that the next pass finds them all still there, and tells of each.
pub async fn every_spread_stays_when_the_word_of_one_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfSpreads<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    spread_on_two(store).await;
    confirmed(log).await;
    let as_it_was = store.spreads().await.unwrap();
    let shop = ("shop", word(200, "shop gone"));
    // The last to be written, blog's being the newer spread.
    let lost = words([shop.clone(), ("blog", unwritable(200, "lost"))]);
    drops(both, CALLED, &lost).await.unwrap_err();
    assert_eq!(store.spreads().await.unwrap(), as_it_was);
    assert!(said(log).await.is_empty(), "nor is shop's told");
    let told = words([shop, ("blog", word(201, "blog gone"))]);
    assert_eq!(drops(both, CALLED, &told).await.unwrap().len(), 2);
    assert_eq!(said(log).await, ["shop gone", "blog gone"]);
}

#[macro_export]
macro_rules! tells_of_spreads_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_spreads_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_spreads_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_spreads_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_spreads_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_spreads_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_spreads; $($how)+;
            a_hand_out_writes_what_is_told_of_each_spread_it_ends_once,
            a_hand_out_refused_or_that_ends_no_spread_writes_nothing,
            ends_no_spread_when_what_is_told_of_one_cannot_be_written,
            each_spread_dropped_has_its_entry_right_after_it,
            a_spread_with_no_word_stays_and_the_word_of_one_that_is_gone_is_not_written,
            a_server_that_called_since_the_cutoff_loses_no_spread_and_nothing_is_told,
            of_two_control_planes_dropping_at_once_one_alone_tells,
            every_spread_stays_when_the_word_of_one_cannot_be_written,
            a_spread_that_begins_has_its_entry_right_after_it,
            a_spread_that_ends_has_the_entry_that_holds_right_after_it,
            a_spread_that_may_not_begin_writes_nothing,
            a_spread_that_leaves_already_or_is_not_there_ends_with_no_entry,
            of_two_control_planes_at_once_one_alone_begins_or_ends_a_spread_and_tells,
            a_spread_does_not_begin_when_its_word_cannot_be_written,
            a_spread_stays_as_it_was_when_the_word_of_its_end_cannot_be_written);
    };
}
