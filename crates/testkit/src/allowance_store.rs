//! The `AllowanceStore` contract: `weft_testkit::allowance_store_contract!((store, guard))`, or `(async make(), run)`.
//! That takes at once never pass the allowance is each adapter's own test: it needs two at once.

use weft_domain::allowance::{Added, DAY};
use weft_domain::{TeamId, Timestamp};
use weft_ports::{AllowanceStore, Took};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// `seconds` after a moment well past the epoch, so a day before it is a moment too.
fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(400 * 24 * 3_600_000 + seconds * 1_000)
}

fn a_day_after(moment: Timestamp) -> Timestamp {
    Timestamp::from_millis(moment.as_millis() + u64::try_from(DAY.as_millis()).unwrap())
}

pub async fn takes_up_to_the_allowance_then_says_when_the_oldest_leaves_the_day(store: &impl AllowanceStore) {
    let acme = team("team_acme");
    assert_eq!(store.take(&acme, Added::Project, 2, at(10), "alw_1").await.unwrap(), Took::Slot);
    assert_eq!(store.take(&acme, Added::Project, 2, at(20), "alw_2").await.unwrap(), Took::Slot);
    assert_eq!(
        store.take(&acme, Added::Project, 2, at(30), "alw_3").await.unwrap(),
        Took::Spent { oldest: at(10) }
    );
    assert_eq!(
        store.take(&acme, Added::Project, 2, at(40), "alw_4").await.unwrap(),
        Took::Spent { oldest: at(10) },
        "a refused take keeps nothing"
    );
}

pub async fn counts_only_what_was_taken_in_the_day_before_now(store: &impl AllowanceStore) {
    let acme = team("team_acme");
    assert_eq!(store.take(&acme, Added::Server, 1, at(10), "alw_1").await.unwrap(), Took::Slot);
    let just_before = Timestamp::from_millis(a_day_after(at(10)).as_millis() - 1);
    assert_eq!(
        store.take(&acme, Added::Server, 1, just_before, "alw_2").await.unwrap(),
        Took::Spent { oldest: at(10) }
    );
    assert_eq!(store.take(&acme, Added::Server, 1, a_day_after(at(10)), "alw_3").await.unwrap(), Took::Slot);
    let next = Timestamp::from_millis(a_day_after(at(10)).as_millis() + 1);
    assert_eq!(
        store.take(&acme, Added::Server, 1, next, "alw_4").await.unwrap(),
        Took::Spent { oldest: a_day_after(at(10)) }
    );
}

pub async fn counts_each_team_and_each_kind_apart(store: &impl AllowanceStore) {
    let (acme, globex) = (team("team_acme"), team("team_globex"));
    assert_eq!(store.take(&acme, Added::Project, 1, at(10), "alw_1").await.unwrap(), Took::Slot);
    assert_eq!(store.take(&acme, Added::Server, 1, at(11), "alw_2").await.unwrap(), Took::Slot);
    assert_eq!(store.take(&globex, Added::Project, 1, at(12), "alw_3").await.unwrap(), Took::Slot);
    assert_eq!(
        store.take(&acme, Added::Project, 1, at(13), "alw_4").await.unwrap(),
        Took::Spent { oldest: at(10) }
    );
}

pub async fn frees_a_slot_given_back_and_only_that_one(store: &impl AllowanceStore) {
    let acme = team("team_acme");
    assert_eq!(store.take(&acme, Added::Project, 2, at(10), "alw_1").await.unwrap(), Took::Slot);
    assert_eq!(store.take(&acme, Added::Project, 2, at(20), "alw_2").await.unwrap(), Took::Slot);
    store.give_back("alw_1").await.unwrap();
    store.give_back("alw_unknown").await.unwrap();
    assert_eq!(store.take(&acme, Added::Project, 2, at(30), "alw_3").await.unwrap(), Took::Slot);
    assert_eq!(
        store.take(&acme, Added::Project, 2, at(40), "alw_4").await.unwrap(),
        Took::Spent { oldest: at(20) }
    );
}

pub async fn reads_a_larger_allowance_against_what_was_taken_under_a_smaller(store: &impl AllowanceStore) {
    let acme = team("team_acme");
    assert_eq!(store.take(&acme, Added::Project, 1, at(10), "alw_1").await.unwrap(), Took::Slot);
    assert_eq!(store.take(&acme, Added::Project, 2, at(20), "alw_2").await.unwrap(), Took::Slot);
    assert_eq!(
        store.take(&acme, Added::Project, 1, at(30), "alw_3").await.unwrap(),
        Took::Spent { oldest: at(10) }
    );
}

#[macro_export]
macro_rules! allowance_store_contract {
    (async $make:expr, $run:path) => {
        mod allowance_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(allowance_store; async $make, $run;
                takes_up_to_the_allowance_then_says_when_the_oldest_leaves_the_day,
                counts_only_what_was_taken_in_the_day_before_now,
                counts_each_team_and_each_kind_apart,
                frees_a_slot_given_back_and_only_that_one,
                reads_a_larger_allowance_against_what_was_taken_under_a_smaller);
        }
    };
    ($make:expr) => {
        mod allowance_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(allowance_store; sync $make;
                takes_up_to_the_allowance_then_says_when_the_oldest_leaves_the_day,
                counts_only_what_was_taken_in_the_day_before_now,
                counts_each_team_and_each_kind_apart,
                frees_a_slot_given_back_and_only_that_one,
                reads_a_larger_allowance_against_what_was_taken_under_a_smaller);
        }
    };
}
