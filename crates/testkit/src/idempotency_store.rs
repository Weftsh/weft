//! The `IdempotencyStore` contract: `weft_testkit::idempotency_store_contract!((store, guard))`, or
//! `(async make(), run)`.

use std::collections::BTreeSet;
use std::future::poll_fn;
use std::task::Poll;

use weft_domain::Timestamp;
use weft_ports::{IdempotencyStore, Taken};

fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

/// Nothing taken before the epoch has expired.
const NONE_EXPIRED: Timestamp = Timestamp::from_millis(0);

pub async fn gives_a_free_key_to_one_request(store: &impl IdempotencyStore) {
    assert_eq!(store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
    assert_eq!(store.take("alice", "k1", "fp-1", at(11), NONE_EXPIRED).await.unwrap(), Taken::InFlight);
    assert_eq!(store.take("alice", "k1", "fp-2", at(12), NONE_EXPIRED).await.unwrap(), Taken::InFlight);
}

pub async fn gives_back_the_answer_recorded_under_a_key(store: &impl IdempotencyStore) {
    store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap();
    store.answer("alice", "k1", 202, b"sealed answer".to_vec()).await.unwrap();
    let found = store.take("alice", "k1", "fp-2", at(11), NONE_EXPIRED).await.unwrap();
    let answered = Taken::Answered {
        fingerprint: "fp-1".to_owned(),
        status: 202,
        sealed_body: b"sealed answer".to_vec(),
    };
    assert_eq!(found, answered, "the first request's fingerprint, whoever asks");
}

pub async fn keeps_keys_apart_by_scope(store: &impl IdempotencyStore) {
    assert_eq!(store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
    assert_eq!(store.take("agent:tok_1", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
}

pub async fn frees_a_key_given_back_but_never_an_answered_one(store: &impl IdempotencyStore) {
    store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap();
    store.give_back("alice", "k1").await.unwrap();
    assert_eq!(store.take("alice", "k1", "fp-2", at(11), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
    store.answer("alice", "k1", 200, b"done".to_vec()).await.unwrap();
    store.give_back("alice", "k1").await.unwrap();
    let found = store.take("alice", "k1", "fp-2", at(12), NONE_EXPIRED).await.unwrap();
    assert!(matches!(found, Taken::Answered { status: 200, .. }), "{found:?}");
}

pub async fn takes_a_key_afresh_once_its_record_expired(store: &impl IdempotencyStore) {
    store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap();
    store.answer("alice", "k1", 200, b"old".to_vec()).await.unwrap();
    assert_eq!(store.take("alice", "k1", "fp-2", at(1_000), at(11)).await.unwrap(), Taken::Fresh);
    assert_eq!(store.take("alice", "k1", "fp-2", at(1_001), at(11)).await.unwrap(), Taken::InFlight);
}

/// `Take` in `specs/tla/Idempotency.tla` is one step, also where the key's record is there and has expired.
pub async fn gives_an_expired_key_to_one_of_ten_at_once(store: &impl IdempotencyStore) {
    for round in 1..=20 {
        // Each round finds the last one's record expired: answered, or cut off.
        let found = ten_at_once(store, round * 100, |_| "k1".to_owned()).await;
        let fresh = found.iter().filter(|taken| **taken == Taken::Fresh).count();
        let busy = found.iter().filter(|taken| **taken == Taken::InFlight).count();
        assert_eq!((fresh, busy), (1, 9), "round {round}: {found:?}");
        if round % 2 == 0 {
            store.answer("alice", "k1", 200, b"old".to_vec()).await.unwrap();
        }
    }
}

/// Each tidies up the keys that the others are taking, and none may stand in another's way.
pub async fn gives_ten_expired_keys_to_the_ten_that_ask_at_once(store: &impl IdempotencyStore) {
    for round in 1..=20 {
        let found = ten_at_once(store, round * 100, |n| format!("k{n}")).await;
        assert_eq!(found, vec![Taken::Fresh; 10], "round {round}");
        let keys: Vec<_> = (0..10).map(|n| format!("k{n}")).collect();
        let kept = store.taken("alice", &keys, at(round * 100)).await.unwrap();
        assert_eq!(kept.len(), 10, "round {round}: one tidied up what another had just taken: {kept:?}");
    }
}

/// What ten requests of alice's find that take their keys at once, where all taken before `now` has expired.
async fn ten_at_once(store: &impl IdempotencyStore, now: u64, key: fn(usize) -> String) -> Vec<Taken> {
    let mut asking: Vec<_> = (0..10)
        .map(|n| Box::pin(async move { store.take("alice", &key(n), "fp", at(now), at(now)).await.unwrap() }))
        .collect();
    let mut found = vec![None; asking.len()];
    poll_fn(|cx| {
        for (one, found) in asking.iter_mut().zip(&mut found) {
            if found.is_none()
                && let Poll::Ready(taken) = one.as_mut().poll(cx)
            {
                *found = Some(taken);
            }
        }
        if found.iter().all(Option::is_some) { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    found.into_iter().flatten().collect()
}

pub async fn keeps_a_key_that_was_cut_off_until_it_expires(store: &impl IdempotencyStore) {
    store.take("alice", "k1", "fp-1", at(10), NONE_EXPIRED).await.unwrap();
    assert_eq!(store.take("alice", "k1", "fp-1", at(1_000), at(10)).await.unwrap(), Taken::InFlight);
    assert_eq!(store.take("alice", "k1", "fp-1", at(1_001), at(11)).await.unwrap(), Taken::Fresh);
}

pub async fn a_take_deletes_its_callers_expired_keys_and_nobody_elses(store: &impl IdempotencyStore) {
    for scope in ["alice", "bob"] {
        store.take(scope, "answered", "fp", at(10), NONE_EXPIRED).await.unwrap();
        store.answer(scope, "answered", 201, b"a token shown once".to_vec()).await.unwrap();
        store.take(scope, "cut off", "fp", at(10), NONE_EXPIRED).await.unwrap();
        store.take(scope, "newer", "fp", at(20), NONE_EXPIRED).await.unwrap();
    }
    assert_eq!(store.take("alice", "k1", "fp", at(30), at(20)).await.unwrap(), Taken::Fresh);
    let asked = ["answered", "cut off", "newer", "k1"].map(str::to_owned);
    let alices = store.taken("alice", &asked, NONE_EXPIRED).await.unwrap();
    assert_eq!(alices, BTreeSet::from(["newer", "k1"].map(str::to_owned)));
    let bobs = store.taken("bob", &asked, NONE_EXPIRED).await.unwrap();
    assert_eq!(bobs, BTreeSet::from(["answered", "cut off", "newer"].map(str::to_owned)), "his own to tidy");
}

pub async fn forgets_what_is_past_its_time_though_its_caller_never_asks_again(store: &impl IdempotencyStore) {
    store.take("gone", "old", "fp", at(10), NONE_EXPIRED).await.unwrap();
    store.answer("gone", "old", 201, b"a token shown once".to_vec()).await.unwrap();
    store.take("cut off", "old", "fp", at(10), NONE_EXPIRED).await.unwrap();
    store.take("alice", "new", "fp", at(20), NONE_EXPIRED).await.unwrap();
    assert_eq!(store.forget_before(at(20)).await.unwrap(), 2, "answered or cut off, whoever's");
    assert_eq!(store.forget_before(at(20)).await.unwrap(), 0);
    assert_eq!(store.take("gone", "old", "fp", at(21), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
    assert_eq!(store.take("alice", "new", "fp", at(21), NONE_EXPIRED).await.unwrap(), Taken::InFlight);
}

pub async fn says_which_of_many_keys_are_taken_in_one_scope(store: &impl IdempotencyStore) {
    store.take("alice", "old", "fp", at(10), NONE_EXPIRED).await.unwrap();
    for key in ["running", "answered", "given back", "not asked for"] {
        store.take("alice", key, "fp", at(20), NONE_EXPIRED).await.unwrap();
    }
    store.answer("alice", "answered", 200, b"done".to_vec()).await.unwrap();
    store.give_back("alice", "given back").await.unwrap();
    store.take("bob", "free", "fp", at(20), NONE_EXPIRED).await.unwrap();
    let asked = ["old", "running", "answered", "given back", "free"].map(str::to_owned);
    let taken = store.taken("alice", &asked, at(20)).await.unwrap();
    assert_eq!(taken, BTreeSet::from(["running", "answered"].map(str::to_owned)), "bob's is his own");
    assert_eq!(store.taken("alice", &[], NONE_EXPIRED).await.unwrap(), BTreeSet::new());
    // Asking took nothing.
    assert_eq!(store.take("alice", "free", "fp", at(21), NONE_EXPIRED).await.unwrap(), Taken::Fresh);
}

#[macro_export]
macro_rules! idempotency_store_contract {
    (async $make:expr, $run:path) => {
        mod idempotency_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(idempotency_store; async $make, $run;
                gives_a_free_key_to_one_request,
                gives_back_the_answer_recorded_under_a_key,
                keeps_keys_apart_by_scope,
                frees_a_key_given_back_but_never_an_answered_one,
                takes_a_key_afresh_once_its_record_expired,
                gives_an_expired_key_to_one_of_ten_at_once,
                gives_ten_expired_keys_to_the_ten_that_ask_at_once,
                keeps_a_key_that_was_cut_off_until_it_expires,
                a_take_deletes_its_callers_expired_keys_and_nobody_elses,
                forgets_what_is_past_its_time_though_its_caller_never_asks_again,
                says_which_of_many_keys_are_taken_in_one_scope);
        }
    };
    ($make:expr) => {
        mod idempotency_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(idempotency_store; sync $make;
                gives_a_free_key_to_one_request,
                gives_back_the_answer_recorded_under_a_key,
                keeps_keys_apart_by_scope,
                frees_a_key_given_back_but_never_an_answered_one,
                takes_a_key_afresh_once_its_record_expired,
                gives_an_expired_key_to_one_of_ten_at_once,
                gives_ten_expired_keys_to_the_ten_that_ask_at_once,
                keeps_a_key_that_was_cut_off_until_it_expires,
                a_take_deletes_its_callers_expired_keys_and_nobody_elses,
                forgets_what_is_past_its_time_though_its_caller_never_asks_again,
                says_which_of_many_keys_are_taken_in_one_scope);
        }
    };
}
