//! The `BillingStore` and `TellsOfPlans` contract: `weft_testkit::billing_store_contract!(make())`, the billing and the
//! activity log of one store. Each team's billing is its own (decision 0041). That a second holder of a team's billing lock waits is each adapter's own test: it needs two
//! at once.

use weft_domain::{PlanStanding, TeamBilling, TeamId, Timestamp};
use weft_ports::{ActivityStore, AlertStore, BillingStore, TellsOfPlans};

use super::tells_of_servers::{confirmed, said, unwritable, word};

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// `of` on a plan at Stripe, with `servers` counted.
fn on_a_plan(of: &str, servers: u64) -> TeamBilling {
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

pub async fn keeps_a_teams_billing_as_it_was_given<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), None);
    let billing = on_a_plan("team_a", 3);
    save(store, &billing).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(billing));
}

pub async fn keeps_the_discounts_a_subscription_has<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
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

pub async fn saving_again_replaces_what_it_kept<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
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

pub async fn keeps_a_team_with_nothing_at_stripe_yet<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    let asked = TeamBilling { checkout: Some("cs_1".to_owned()), ..TeamBilling::new(team("team_a")) };
    save(store, &asked).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(asked));
}

pub async fn never_reads_or_replaces_another_teams_billing<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    save(store, &on_a_plan("team_a", 3)).await;
    save(store, &on_a_plan("team_b", 1)).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), Some(on_a_plan("team_a", 3)));
    assert_eq!(store.billing(&team("team_b")).await.unwrap(), Some(on_a_plan("team_b", 1)));
}

pub async fn lists_every_team_with_a_subscription<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    save(store, &on_a_plan("team_a", 3)).await;
    save(store, &TeamBilling::new(team("team_b"))).await;
    save(store, &on_a_plan("team_c", 1)).await;
    let mut listed: Vec<String> =
        store.billings().await.unwrap().into_iter().map(|b| b.team.as_str().to_owned()).collect();
    listed.sort();
    assert_eq!(listed, ["team_a", "team_c"]);
}

pub async fn finds_a_team_by_its_stripe_customer<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    save(store, &on_a_plan("team_a", 2)).await;
    save(store, &on_a_plan("team_b", 1)).await;
    assert_eq!(store.billing_for_customer("cus_team_a").await.unwrap().map(|b| b.team), Some(team("team_a")));
    assert_eq!(store.billing_for_customer("cus_nobody").await.unwrap(), None);
}

pub async fn saves_nothing_under_another_teams_lock<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    let theirs = store.lock_billing(&team("team_b")).await.unwrap();
    assert!(store.save_billing(&theirs, &on_a_plan("team_a", 3)).await.is_err());
    store.unlock_billing(theirs).await;
    assert_eq!(store.billing(&team("team_a")).await.unwrap(), None);
}

/// A plan's new standing is kept with the word that tells of it, or not at all: Stripe is told that it did not take, and
/// says it again.
pub async fn moves_a_plan_with_its_word_or_not_at_all<S, A>((store, log): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let before = on_a_plan("team_a", 3);
    save(store, &before).await;
    let lapsed = TeamBilling { standing: PlanStanding::Lapsed, ..before.clone() };
    let lock = store.lock_billing(&lapsed.team).await.unwrap();
    store.move_plan(log, &lock, &lapsed, &unwritable(10, "lost")).await.unwrap_err();
    assert_eq!(store.billing(&lapsed.team).await.unwrap(), Some(before.clone()), "as it was");
    store.move_plan(log, &lock, &on_a_plan("team_b", 1), &word(10, "not theirs")).await.unwrap_err();
    assert_eq!(store.billing(&team("team_b")).await.unwrap(), None, "another team's lock moves nothing");
    store.move_plan(log, &lock, &lapsed, &word(11, "the plan lapsed")).await.unwrap();
    store.unlock_billing(lock).await;
    assert_eq!(store.billing(&lapsed.team).await.unwrap(), Some(lapsed));
    assert_eq!(said(log).await, ["the plan lapsed"]);
}

pub async fn gives_a_teams_lock_back_for_its_next_holder<S, A>((store, _): &(S, A))
where
    S: TellsOfPlans<A>,
    A: ActivityStore + AlertStore,
{
    let first = store.lock_billing(&team("team_a")).await.unwrap();
    let theirs = store.lock_billing(&team("team_b")).await.unwrap();
    store.unlock_billing(first).await;
    let again = store.lock_billing(&team("team_a")).await.unwrap();
    store.unlock_billing(again).await;
    store.unlock_billing(theirs).await;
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
                lists_every_team_with_a_subscription, finds_a_team_by_its_stripe_customer,
                saves_nothing_under_another_teams_lock, moves_a_plan_with_its_word_or_not_at_all,
                gives_a_teams_lock_back_for_its_next_holder);
        }
    };
    ($make:expr) => {
        mod billing_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_store; sync $make;
                keeps_a_teams_billing_as_it_was_given, keeps_the_discounts_a_subscription_has, saving_again_replaces_what_it_kept,
                keeps_a_team_with_nothing_at_stripe_yet, never_reads_or_replaces_another_teams_billing,
                lists_every_team_with_a_subscription, finds_a_team_by_its_stripe_customer,
                saves_nothing_under_another_teams_lock, moves_a_plan_with_its_word_or_not_at_all,
                gives_a_teams_lock_back_for_its_next_holder);
        }
    };
}
