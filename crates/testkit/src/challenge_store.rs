//! The `ChallengeStore` contract: `weft_testkit::challenge_store_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::{ServerId, Timestamp};
use weft_ports::{ChallengeStore, StoredChallenge};

/// 7 December 2026, in milliseconds.
const NOW: Timestamp = Timestamp::from_millis(1_796_666_400_000);
const AT: &str = "_acme-challenge.preview.test";

fn value(c: char) -> String {
    std::iter::repeat_n(c, 42).chain(std::iter::once('A')).collect()
}

fn challenge(server: &str, value: &str, minutes: u64) -> StoredChallenge {
    StoredChallenge {
        server: ServerId::parse(server).unwrap(),
        name: AT.to_owned(),
        value: value.to_owned(),
        until: NOW.plus(Duration::from_secs(minutes * 60)),
    }
}

fn later(minutes: u64) -> Timestamp {
    NOW.plus(Duration::from_secs(minutes * 60))
}

pub async fn keeps_each_servers_value_until_its_lease_runs_out(store: &impl ChallengeStore) {
    assert!(store.live_challenges(NOW).await.unwrap().is_empty(), "a new store keeps nothing");
    let (a, b) = (challenge("srv_b", &value('a'), 10), challenge("srv_a", &value('b'), 5));
    store.store_challenge(a.clone(), NOW).await.unwrap();
    store.store_challenge(b.clone(), NOW).await.unwrap();
    assert_eq!(store.live_challenges(NOW).await.unwrap(), [a.clone(), b]);
    assert_eq!(store.live_challenges(later(5)).await.unwrap(), [a], "a lease runs out at its time");
    assert!(store.live_challenges(later(10)).await.unwrap().is_empty());
}

pub async fn moves_the_lease_of_a_value_stored_again(store: &impl ChallengeStore) {
    store.store_challenge(challenge("srv_a", &value('a'), 1), NOW).await.unwrap();
    let again = challenge("srv_a", &value('a'), 10);
    store.store_challenge(again.clone(), NOW).await.unwrap();
    assert_eq!(store.live_challenges(later(5)).await.unwrap(), [again], "kept once, with the later lease");
}

pub async fn drops_one_servers_value_and_leaves_every_other(store: &impl ChallengeStore) {
    let same = value('a');
    let (mine, theirs) = (challenge("srv_a", &same, 10), challenge("srv_b", &same, 10));
    let other = challenge("srv_a", &value('b'), 10);
    for kept in [&mine, &theirs, &other] {
        store.store_challenge(kept.clone(), NOW).await.unwrap();
    }
    store.drop_challenge(&mine.server, AT, &same).await.unwrap();
    store.drop_challenge(&mine.server, AT, &value('c')).await.unwrap();
    store.drop_challenge(&ServerId::parse("srv_never").unwrap(), AT, &same).await.unwrap();
    assert_eq!(store.live_challenges(NOW).await.unwrap(), [theirs, other]);
}

pub async fn forgets_what_ran_out_when_it_next_stores(store: &impl ChallengeStore) {
    store.store_challenge(challenge("srv_a", &value('a'), 1), NOW).await.unwrap();
    let fresh = StoredChallenge { until: later(20), ..challenge("srv_b", &value('b'), 0) };
    store.store_challenge(fresh.clone(), later(2)).await.unwrap();
    assert_eq!(
        store.live_challenges(NOW).await.unwrap(),
        [fresh],
        "what ran out is gone, whenever it is read"
    );
}

#[macro_export]
macro_rules! challenge_store_contract {
    (async $make:expr, $run:path) => {
        mod challenge_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(challenge_store; async $make, $run;
                keeps_each_servers_value_until_its_lease_runs_out,
                moves_the_lease_of_a_value_stored_again,
                drops_one_servers_value_and_leaves_every_other,
                forgets_what_ran_out_when_it_next_stores);
        }
    };
    ($make:expr) => {
        mod challenge_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(challenge_store; sync $make;
                keeps_each_servers_value_until_its_lease_runs_out,
                moves_the_lease_of_a_value_stored_again,
                drops_one_servers_value_and_leaves_every_other,
                forgets_what_ran_out_when_it_next_stores);
        }
    };
}
