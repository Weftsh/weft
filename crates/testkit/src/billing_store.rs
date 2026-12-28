//! The `BillingStore` contract: `weft_testkit::billing_store_contract!(make())`. Each team's billing is its own
//! (decision 0041). That a second holder of a team's billing lock waits for one of another process is each adapter's
//! own test.

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;

use weft_domain::{PlanStanding, TeamBilling, TeamId, Timestamp};
use weft_ports::{BillingStore, BillingStoreError, MOST_WAIT_FOR_BILLING};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// `of` on a plan at Stripe, with `servers` counted.
pub(super) fn on_a_plan(of: &str, servers: u64) -> TeamBilling {
    TeamBilling {
        team: team(of),
        customer: Some(format!("cus_{of}")),
        subscription: Some(format!("sub_{of}")),
        item: Some(format!("si_{of}")),
        standing: PlanStanding::Active,
        quantity: servers,
        period_end: Some(Timestamp::from_millis(1_767_225_600_000)),
        ends_at_period_end: false,
        checkout: Some(format!("cs_{of}")),
        discounts: Vec::new(),
    }
}

/// Saves `billing` as whatever changes a plan does: under its team's billing lock.
pub async fn save(store: &impl BillingStore, billing: &TeamBilling) {
    let lock = store.lock_billing(&billing.team).await.unwrap();
    store.save_billing(&lock, billing).await.unwrap();
    store.unlock_billing(lock).await;
}

pub async fn keeps_a_teams_billing_as_it_was_given(store: &impl BillingStore) {
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), None);
    let billing = on_a_plan("team_a", 3);
    save(store, &billing).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(billing));
}

pub async fn keeps_the_discounts_a_subscription_has(store: &impl BillingStore) {
    let discounted = TeamBilling {
        discounts: vec![weft_domain::Discount {
            name: Some("Early 25 (80% off forever)".to_owned()),
            percent_off: Some(8_000),
            amount_off: None,
            currency: None,
            duration: "forever".to_owned(),
            duration_in_months: None,
            ends_at: None,
        }],
        ..on_a_plan("team_a", 2)
    };
    save(store, &discounted).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(discounted.clone()));
    assert_eq!(store.billings().await.unwrap(), vec![discounted]);
    save(store, &on_a_plan("team_a", 2)).await;
    assert_eq!(
        store.billing(&team("team_a")).await.unwrap(),
        Some(on_a_plan("team_a", 2)),
        "a discount removed"
    );
}

pub async fn saving_again_replaces_what_it_kept(store: &impl BillingStore) {
    save(store, &on_a_plan("team_a", 3)).await;
    let lapsed = TeamBilling {
        standing: PlanStanding::Lapsed,
        ends_at_period_end: true,
        period_end: None,
        checkout: None,
        ..on_a_plan("team_a", 4)
    };
    save(store, &lapsed).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(lapsed));
}

pub async fn keeps_a_team_with_nothing_at_stripe_yet(store: &impl BillingStore) {
    let asked = TeamBilling { checkout: Some("cs_1".to_owned()), ..TeamBilling::new(team("team_a")) };
    save(store, &asked).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(asked));
}

pub async fn never_reads_or_replaces_another_teams_billing(store: &impl BillingStore) {
    save(store, &on_a_plan("team_a", 3)).await;
    save(store, &on_a_plan("team_b", 1)).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(on_a_plan("team_a", 3)));
    assert_eq!(store.billing(&team("team_b")).await.unwrap(), Some(on_a_plan("team_b", 1)));
}

pub async fn lists_every_team_with_a_subscription(store: &impl BillingStore) {
    save(store, &on_a_plan("team_a", 3)).await;
    save(store, &TeamBilling::new(team("team_b"))).await;
    save(store, &on_a_plan("team_c", 1)).await;
    let mut listed: Vec<String> =
        store.billings().await.unwrap().into_iter().map(|b| b.team.as_str().to_owned()).collect();
    listed.sort();
    assert_eq!(listed, ["team_a", "team_c"]);
}

/// What `billing` answers of each team asked for: a plan that lapsed as lapsed, and one of a team with nothing at Stripe.
pub async fn answers_the_billing_of_each_team_asked_for(store: &impl BillingStore) {
    let lapsed = TeamBilling { standing: PlanStanding::Lapsed, ..on_a_plan("team_c", 1) };
    for billing in [&on_a_plan("team_a", 3), &on_a_plan("team_b", 2), &lapsed] {
        save(store, billing).await;
    }
    let asked = ["team_c", "team_a", "team_none", "team_c"].map(team);
    let expected = [
        (team("team_a"), Ok(Some(on_a_plan("team_a", 3)))),
        (team("team_c"), Ok(Some(lapsed))),
        (team("team_none"), Ok(None)),
    ];
    assert_eq!(store.billings_of(&asked).await.unwrap(), expected.into(), "and nothing of team_b's");
    assert!(store.billings_of(&[]).await.unwrap().is_empty(), "no team asked for is no answer");
}

pub async fn finds_a_team_by_its_stripe_customer(store: &impl BillingStore) {
    save(store, &on_a_plan("team_a", 2)).await;
    save(store, &on_a_plan("team_b", 1)).await;
    assert_eq!(store.billing_for_customer("cus_team_a").await.unwrap().map(|b| b.team), Some(team("team_a")));
    assert_eq!(store.billing_for_customer("cus_nobody").await.unwrap(), None);
}

pub async fn saves_nothing_under_another_teams_lock(store: &impl BillingStore) {
    let theirs = store.lock_billing(&team("team_b")).await.unwrap();
    assert!(store.save_billing(&theirs, &on_a_plan("team_a", 3)).await.is_err());
    store.unlock_billing(theirs).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), None);
}

pub async fn gives_a_teams_lock_back_for_its_next_holder(store: &impl BillingStore) {
    let first = store.lock_billing(&team("team_a")).await.unwrap();
    let theirs = store.lock_billing(&team("team_b")).await.unwrap();
    store.unlock_billing(first).await;
    let again = store.lock_billing(&team("team_a")).await.unwrap();
    store.unlock_billing(again).await;
    store.unlock_billing(theirs).await;
}

/// A request that ends early, as when whoever asked hangs up, drops the lock it holds or waits for: nobody after it waits
/// for a lock that no one holds.
pub async fn a_request_dropped_as_it_holds_or_waits_for_a_lock_leaves_it_free(store: &impl BillingStore) {
    let team_a = team("team_a");
    drop(store.lock_billing(&team_a).await.unwrap());
    let held = store.lock_billing(&team_a).await.unwrap();
    {
        let mut waits = pin!(store.lock_billing(&team_a));
        let asked = poll_fn(|cx| Poll::Ready(waits.as_mut().poll(cx).is_pending()));
        assert!(asked.await, "it waits for the holder");
    }
    store.unlock_billing(held).await;
    let next = store.lock_billing(&team_a).await.unwrap();
    store.unlock_billing(next).await;
}

/// A deploy goes live under the lock a plan is written under, so neither is judged by half of the other.
pub async fn has_one_lock_for_a_teams_deploys_and_its_plan(store: &impl BillingStore) {
    let team_a = team("team_a");
    let deploy = store.lock_billing_for_a_deploy(&team_a).await.unwrap();
    let mut plan = pin!(store.lock_billing(&team_a));
    let waits = poll_fn(|cx| Poll::Ready(plan.as_mut().poll(cx).is_pending()));
    assert!(waits.await, "it waits for the deploy");
    store.unlock_billing(deploy).await;
    let plan = plan.await.unwrap();
    let mut deploy = pin!(store.lock_billing_for_a_deploy(&team_a));
    let waits = poll_fn(|cx| Poll::Ready(deploy.as_mut().poll(cx).is_pending()));
    assert!(waits.await, "and the deploy for it");
    store.unlock_billing(plan).await;
    store.unlock_billing(deploy.await.unwrap()).await;
}

/// A team's agents may report as many deploys as they like at once, and none of them may keep the rest of the control
/// plane waiting: past the most that wait their turn, each is told so at once.
pub async fn lets_so_many_wait_for_a_teams_lock_and_tells_the_next_it_is_busy(store: &impl BillingStore) {
    let first = store.lock_billing(&team("team_a")).await.unwrap();
    let turn = || async {
        let lock = store.lock_billing(&team("team_a")).await?;
        store.unlock_billing(lock).await;
        Ok(())
    };
    let mut waiting: Vec<_> = (0..MOST_WAIT_FOR_BILLING).map(|_| Box::pin(turn())).collect();
    let mut late = pin!(turn());
    let told = poll_fn(|cx| {
        for waits in &mut waiting {
            assert!(waits.as_mut().poll(cx).is_pending(), "it waits while the lock is held");
        }
        Poll::Ready(late.as_mut().poll(cx))
    });
    assert_eq!(told.await, Poll::Ready(Err(BillingStoreError::Busy)), "one more than may wait");
    let theirs = store.lock_billing(&team("team_b")).await.unwrap();
    store.unlock_billing(theirs).await;
    // One that gives up leaves its place to the next.
    drop(waiting.pop());
    waiting.push(Box::pin(turn()));
    let next = waiting.len() - 1;
    let waits = poll_fn(|cx| Poll::Ready(waiting[next].as_mut().poll(cx))).await;
    assert!(waits.is_pending(), "{waits:?}");
    store.unlock_billing(first).await;
    let mut left = waiting.len();
    let mut done = vec![false; left];
    poll_fn(|cx| {
        for (waits, done) in waiting.iter_mut().zip(&mut done).filter(|(_, done)| !**done) {
            if let Poll::Ready(turn) = waits.as_mut().poll(cx) {
                turn.unwrap();
                (*done, left) = (true, left - 1);
            }
        }
        if left == 0 { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    turn().await.unwrap();
}

#[macro_export]
macro_rules! billing_store_contract {
    (async $make:expr, $run:path) => {
        mod billing_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_store; async $make, $run;
                keeps_a_teams_billing_as_it_was_given, keeps_the_discounts_a_subscription_has, saving_again_replaces_what_it_kept,
                keeps_a_team_with_nothing_at_stripe_yet, never_reads_or_replaces_another_teams_billing,
                lists_every_team_with_a_subscription, answers_the_billing_of_each_team_asked_for,
                finds_a_team_by_its_stripe_customer,
                saves_nothing_under_another_teams_lock,
                gives_a_teams_lock_back_for_its_next_holder,
                a_request_dropped_as_it_holds_or_waits_for_a_lock_leaves_it_free,
                has_one_lock_for_a_teams_deploys_and_its_plan,
                lets_so_many_wait_for_a_teams_lock_and_tells_the_next_it_is_busy);
        }
    };
    ($make:expr) => {
        mod billing_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_store; sync $make;
                keeps_a_teams_billing_as_it_was_given, keeps_the_discounts_a_subscription_has, saving_again_replaces_what_it_kept,
                keeps_a_team_with_nothing_at_stripe_yet, never_reads_or_replaces_another_teams_billing,
                lists_every_team_with_a_subscription, answers_the_billing_of_each_team_asked_for,
                finds_a_team_by_its_stripe_customer,
                saves_nothing_under_another_teams_lock,
                gives_a_teams_lock_back_for_its_next_holder,
                a_request_dropped_as_it_holds_or_waits_for_a_lock_leaves_it_free,
                has_one_lock_for_a_teams_deploys_and_its_plan,
                lets_so_many_wait_for_a_teams_lock_and_tells_the_next_it_is_busy);
        }
    };
}
