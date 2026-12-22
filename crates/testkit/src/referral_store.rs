//! The `ReferralStore` contract: `weft_testkit::referral_store_contract!((store, guard))`, or `(async make(), run)`.

use weft_domain::{GitHubLogin, Referral, ReferralCode, ReferralStanding, TeamId, Timestamp};
use weft_ports::ReferralStore;

fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

/// `referred` signed up with octocat's code: the referral `id`, waiting for a paid invoice.
async fn signed_up(store: &impl ReferralStore, id: &str, referred: &str) -> Referral {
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
        stripe_balance_tx: None,
        created_at: at(2),
        credited_at: None,
    };
    store.attribute(referral).await.unwrap()
}

pub async fn keeps_a_persons_first_code_and_a_teams_first_referral(store: &impl ReferralStore) {
    let first = signed_up(store, "rfr_1", "hubot").await;
    let octocat = first.referrer.clone();
    let other = ReferralCode { login: octocat.clone(), code: "zyxwvutsrq".to_owned(), created_at: at(3) };
    assert_eq!(store.ensure_code(&other).await.unwrap().code, first.code);
    assert_eq!(store.by_code(&first.code).await.unwrap().map(|code| code.login), Some(octocat.clone()));
    assert_eq!(store.by_code("zyxwvutsrq").await.unwrap(), None);
    assert_eq!(signed_up(store, "rfr_2", "hubot").await, first, "the team is referred already");
    assert_eq!(store.referral_for_team(&first.referred_team).await.unwrap(), Some(first.clone()));
    let second = signed_up(store, "rfr_3", "monalisa").await;
    assert_eq!(store.referrals_of(&octocat).await.unwrap(), [second, first], "the newest first");
}

/// Every try at Stripe sends the same amount under the referral's key, whatever a later invoice paid.
pub async fn settles_what_a_referral_credits_once(store: &impl ReferralStore) {
    let referral = signed_up(store, "rfr_1", "hubot").await;
    let settled = store.settle_award("rfr_1", 100, at(3)).await.unwrap().unwrap();
    assert_eq!(settled, Referral { amount_cents: 100, ..referral });
    assert_eq!(store.settle_award("rfr_1", 500, at(4)).await.unwrap(), Some(settled), "already settled");
    assert_eq!(store.settle_award("rfr_none", 100, at(3)).await.unwrap(), None);
}

/// A later try is told the customer an earlier one asked for the credit of, unless Stripe has it no more.
pub async fn keeps_the_customer_a_credit_is_first_asked_for(store: &impl ReferralStore) {
    signed_up(store, "rfr_1", "hubot").await;
    let kept = async |customer: &str, gone: Option<&str>| {
        store.credit_to("rfr_1", customer, gone).await.unwrap().unwrap()
    };
    assert_eq!(kept("cus_1", None).await, "cus_1");
    assert_eq!(kept("cus_2", None).await, "cus_1", "the referrer is billed as another since");
    assert_eq!(kept("cus_2", Some("cus_1")).await, "cus_2", "Stripe has the first no more");
    assert_eq!(kept("cus_3", Some("cus_1")).await, "cus_2", "another try had heard so already");
    assert_eq!(store.credit_to("rfr_none", "cus_1", None).await.unwrap(), None);
    store.mark_credited("rfr_1", "cbt_1", at(5)).await.unwrap().unwrap();
    assert_eq!(store.credit_to("rfr_1", "cus_2", None).await.unwrap(), None, "credited already");
}

pub async fn marks_a_referral_credited_once_with_what_was_settled(store: &impl ReferralStore) {
    let referral = signed_up(store, "rfr_1", "hubot").await;
    store.settle_award("rfr_1", 100, at(3)).await.unwrap().unwrap();
    let credited = store.mark_credited("rfr_1", "cbt_1", at(5)).await.unwrap().unwrap();
    let expected = Referral {
        amount_cents: 100,
        standing: ReferralStanding::Credited,
        stripe_balance_tx: Some("cbt_1".to_owned()),
        credited_at: Some(at(5)),
        ..referral
    };
    assert_eq!(credited, expected);
    assert_eq!(store.mark_credited("rfr_1", "cbt_2", at(6)).await.unwrap(), None, "credited already");
    assert_eq!(store.settle_award("rfr_1", 500, at(7)).await.unwrap(), Some(expected), "and settled");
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
                keeps_the_customer_a_credit_is_first_asked_for,
                marks_a_referral_credited_once_with_what_was_settled);
        }
    };
    ($make:expr) => {
        mod referral_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(referral_store; sync $make;
                keeps_a_persons_first_code_and_a_teams_first_referral,
                settles_what_a_referral_credits_once,
                keeps_the_customer_a_credit_is_first_asked_for,
                marks_a_referral_credited_once_with_what_was_settled);
        }
    };
}
