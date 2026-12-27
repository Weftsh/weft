//! The `IdempotencyStore` contract: `weft_testkit::idempotency_store_contract!((store, guard))`, or
//! `(async make(), run)`.

use std::collections::BTreeSet;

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
                forgets_what_is_past_its_time_though_its_caller_never_asks_again,
                says_which_of_many_keys_are_taken_in_one_scope);
        }
    };
}
