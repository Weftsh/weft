//! The contract of what a team is told as a deploy's memory ends its production's spreads (decisions 0178 and 1028,
//! `specs/tla/SpreadEnded.tla`): `weft_testkit::tells_of_spreads_contract!(((servers, activity), guard))`, or
//! `(async make(), run)`, the servers and the activity log of one store. It looks in the log right after `hand_memory`,
//! with no call in between: nothing may be left to its caller.

use weft_domain::{NotHanded, SpreadPhase, SpreadStep};
use weft_ports::{ActivityStore, AlertStore, MoveStore, ServerStore, SpreadStore, Word};

use super::spread_store::{has, on, serves_on, shop_with, wants_on};
use super::tells_of_servers::{confirmed, said, unwritable, word};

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
            ends_no_spread_when_what_is_told_of_one_cannot_be_written);
    };
}
