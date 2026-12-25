//! The `ReferralStore` contract: `weft_testkit::referral_store_contract!((store, guard))`, or `(async make(), run)`.

use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use weft_domain::{GitHubLogin, Referral, ReferralCode, ReferralStanding, TeamId, Timestamp};
use weft_ports::ReferralStore;

fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

/// `referred` signed up with octocat's code at `millis`: the referral `id`, waiting for a paid invoice.
pub async fn signed_up(store: &impl ReferralStore, id: &str, referred: &str, millis: u64) -> Referral {
    let login = |login: &str| GitHubLogin::parse(login).unwrap();
    let code = ReferralCode { login: login("octocat"), code: "abcdefghjk".to_owned(), created_at: at(1) };
    let code = store.ensure_code(&code).await.unwrap();
    let referral = Referral {
        id: id.to_owned(),
        referrer: code.login,
        referred_team: TeamId::own(&login(referred)),
        referred_login: login(referred),
        code: code.code,
        standing: ReferralStanding::Pending,
        amount_cents: 500,
        award_customer: None,
        award_moved_to: None,
        stripe_balance_tx: None,
        created_at: at(millis),
        credited_at: None,
    };
    store.attribute(referral).await.unwrap()
}

pub async fn keeps_a_persons_first_code_and_a_teams_first_referral(store: &impl ReferralStore) {
    let first = signed_up(store, "rfr_1", "hubot", 2).await;
    let octocat = first.referrer.clone();
    let other = ReferralCode { login: octocat.clone(), code: "zyxwvutsrq".to_owned(), created_at: at(3) };
    assert_eq!(store.ensure_code(&other).await.unwrap().code, first.code);
    assert_eq!(store.by_code(&first.code).await.unwrap().map(|code| code.login), Some(octocat.clone()));
    assert_eq!(store.by_code("zyxwvutsrq").await.unwrap(), None);
    assert_eq!(signed_up(store, "rfr_2", "hubot", 2).await, first, "the team is referred already");
    assert_eq!(store.referral_for_team(&first.referred_team).await.unwrap(), Some(first.clone()));
    let second = signed_up(store, "rfr_3", "monalisa", 2).await;
    assert_eq!(store.referrals_of(&octocat).await.unwrap(), [second, first], "the newest first");
}

/// Every try at Stripe sends the same amount under the referral's key, whatever a later invoice paid and whoever the
/// referrer has become there since.
pub async fn settles_what_a_referral_credits_once(store: &impl ReferralStore) {
    let referral = signed_up(store, "rfr_1", "hubot", 2).await;
    let settled = store.settle_award("rfr_1", "cus_1", 100, at(3)).await.unwrap().unwrap();
    let first = Some("cus_1".to_owned());
    assert_eq!(settled, Referral { amount_cents: 100, award_customer: first, ..referral });
    let again = store.settle_award("rfr_1", "cus_2", 500, at(4)).await.unwrap();
    assert_eq!(again, Some(settled), "already settled");
    assert_eq!(store.settle_award("rfr_none", "cus_1", 100, at(3)).await.unwrap(), None);
}

pub async fn marks_a_referral_credited_once_with_what_was_settled(store: &impl ReferralStore) {
    let referral = signed_up(store, "rfr_1", "hubot", 2).await;
    store.settle_award("rfr_1", "cus_1", 100, at(3)).await.unwrap().unwrap();
    let credited = store.mark_credited("rfr_1", "cbt_1", at(5)).await.unwrap().unwrap();
    let expected = Referral {
        amount_cents: 100,
        award_customer: Some("cus_1".to_owned()),
        standing: ReferralStanding::Credited,
        stripe_balance_tx: Some("cbt_1".to_owned()),
        credited_at: Some(at(5)),
        ..referral
    };
    assert_eq!(credited, expected);
    assert_eq!(store.mark_credited("rfr_1", "cbt_2", at(6)).await.unwrap(), None, "credited already");
    assert_eq!(
        store.settle_award("rfr_1", "cus_2", 500, at(7)).await.unwrap(),
        Some(expected),
        "and settled"
    );
}

const DAY: Duration = Duration::from_millis(100);

/// The ids of those taken at `millis`, at most two, none twice within a hundred.
async fn two_taken(store: &impl ReferralStore, millis: u64) -> Vec<String> {
    let taken = store.take_waiting(at(millis), DAY, 2).await.unwrap();
    taken.into_iter().map(|referral| referral.id).collect()
}

/// Two made in the same millisecond, across the end of what is taken, go by their ids' bytes.
pub async fn gives_each_waiting_referral_once_a_day_those_never_given_first(store: &impl ReferralStore) {
    assert!(two_taken(store, 10).await.is_empty(), "nobody was referred");
    let made = [("rfr_5", 9), ("rfr_a", 4), ("rfr_1", 7), ("rfr_9", 3), ("rfr_B", 4)];
    for (n, (id, millis)) in made.into_iter().enumerate() {
        signed_up(store, id, &format!("hubot-{n}"), millis).await;
    }
    take_in_turn(
        store,
        &[
            (10, &["rfr_9", "rfr_B"], "the oldest made"),
            (11, &["rfr_a", "rfr_1"], "those never taken"),
            (12, &["rfr_5"], "the last one"),
            (109, &[], "a day has not passed since any was taken"),
            (110, &["rfr_9", "rfr_B"], "a day since these two, and no others"),
        ],
    )
    .await;
    signed_up(store, "rfr_0", "monalisa", 120).await;
    take_in_turn(
        store,
        &[
            (211, &["rfr_0", "rfr_a"], "never taken, then the longest ago"),
            (211, &["rfr_1", "rfr_5"], "the longest ago"),
            (211, &["rfr_9", "rfr_B"], "all of them, a day after each was taken"),
            (211, &[], "each was taken now"),
        ],
    )
    .await;
}

/// Takes two at each time in turn, and holds what is given to the ids beside it.
async fn take_in_turn(store: &impl ReferralStore, turns: &[(u64, &[&str], &str)]) {
    for (millis, ids, why) in turns {
        assert_eq!(two_taken(store, *millis).await, *ids, "at {millis}: {why}");
    }
}

pub async fn never_gives_a_credited_referral(store: &impl ReferralStore) {
    for n in 1..=4 {
        signed_up(store, &format!("rfr_{n}"), &format!("hubot-{n}"), n).await;
    }
    assert_eq!(two_taken(store, 10).await, ["rfr_1", "rfr_2"]);
    // One taken before, and one never taken.
    for id in ["rfr_1", "rfr_3"] {
        store.settle_award(id, "cus_1", 100, at(11)).await.unwrap().unwrap();
        store.mark_credited(id, "cbt_1", at(12)).await.unwrap().unwrap();
    }
    let settled = store.settle_award("rfr_4", "cus_1", 100, at(13)).await.unwrap().unwrap();
    let taken = store.take_waiting(at(110), DAY, 5).await.unwrap();
    assert_eq!(taken.first(), Some(&settled), "settled and not credited, it still waits");
    assert_eq!(taken.iter().map(|referral| referral.id.as_str()).collect::<Vec<_>>(), ["rfr_4", "rfr_2"]);
}

/// `OnceADay` in `specs/tla/ReferralPass.tla`; `must-fail-split` reads whom to take and marks them after.
pub async fn gives_no_referral_to_two_that_take_at_once(store: &impl ReferralStore) {
    for n in 0..20 {
        signed_up(store, &format!("rfr_{n:02}"), &format!("hubot-{n}"), n).await;
    }
    let mut given = Vec::new();
    for round in 0..20 {
        let (mut one, mut other) = (pin!(two_taken(store, 30 + round)), pin!(two_taken(store, 30 + round)));
        let (mut first, mut second) = (None, None);
        poll_fn(|cx| {
            for (taking, taken) in [(one.as_mut(), &mut first), (other.as_mut(), &mut second)] {
                if taken.is_none()
                    && let Poll::Ready(ids) = taking.poll(cx)
                {
                    *taken = Some(ids);
                }
            }
            if first.is_some() && second.is_some() { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
        given.extend(first.into_iter().chain(second).flatten());
    }
    given.sort();
    let all: Vec<_> = (0..20).map(|n| format!("rfr_{n:02}")).collect();
    assert_eq!(given, all, "each once");
}

/// As a try writes it once Stripe has a customer no more, before it credits another (`specs/tla/ReferralReward.tla`).
pub async fn moves_a_credit_once_from_each_customer(store: &impl ReferralStore) {
    signed_up(store, "rfr_1", "hubot", 2).await;
    let settled = store.settle_award("rfr_1", "cus_a", 100, at(3)).await.unwrap().unwrap();
    let to = |customer: &str| Some(Referral { award_moved_to: Some(customer.to_owned()), ..settled.clone() });
    assert_eq!(store.move_award("rfr_1", "cus_a", "cus_b").await.unwrap(), to("cus_b"));
    assert_eq!(store.move_award("rfr_1", "cus_a", "cus_c").await.unwrap(), to("cus_b"), "the first stands");
    assert_eq!(store.referral_for_team(&settled.referred_team).await.unwrap(), to("cus_b"), "and is kept");
    assert_eq!(store.move_award("rfr_1", "cus_b", "cus_c").await.unwrap(), to("cus_c"));
}

pub async fn moves_no_credit_that_is_made_or_not_settled(store: &impl ReferralStore) {
    let waiting = signed_up(store, "rfr_1", "hubot", 2).await;
    assert_eq!(store.move_award("rfr_1", "cus_a", "cus_b").await.unwrap(), Some(waiting));
    store.settle_award("rfr_1", "cus_a", 100, at(3)).await.unwrap().unwrap();
    let credited = store.mark_credited("rfr_1", "cbt_1", at(5)).await.unwrap();
    assert!(credited.is_some());
    assert_eq!(store.move_award("rfr_1", "cus_a", "cus_b").await.unwrap(), credited);
    assert_eq!(store.move_award("rfr_none", "cus_a", "cus_b").await.unwrap(), None);
}

#[macro_export]
macro_rules! referral_store_contract {
    (async $make:expr, $run:path) => {
        mod referral_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(referral_store; async $make, $run;
                keeps_a_persons_first_code_and_a_teams_first_referral,
                settles_what_a_referral_credits_once,
                marks_a_referral_credited_once_with_what_was_settled,
                gives_each_waiting_referral_once_a_day_those_never_given_first,
                never_gives_a_credited_referral,
                gives_no_referral_to_two_that_take_at_once,
                moves_a_credit_once_from_each_customer,
                moves_no_credit_that_is_made_or_not_settled);
        }
    };
    ($make:expr) => {
        mod referral_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(referral_store; sync $make;
                keeps_a_persons_first_code_and_a_teams_first_referral,
                settles_what_a_referral_credits_once,
                marks_a_referral_credited_once_with_what_was_settled,
                gives_each_waiting_referral_once_a_day_those_never_given_first,
                never_gives_a_credited_referral,
                gives_no_referral_to_two_that_take_at_once,
                moves_a_credit_once_from_each_customer,
                moves_no_credit_that_is_made_or_not_settled);
        }
    };
}
