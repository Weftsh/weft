//! The `TellsOfBilling` contract (`specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_billing_contract!(((billing, activity), guard))`, or `(async make(), run)`, the teams' billing
//! and the activity log of one store. It looks in the log right after the step, with no call in between: nothing may be
//! left to its caller.

use weft_domain::{PlanStanding, TeamBilling};
use weft_ports::{ActivityStore, AlertStore, BillingStore, BillingStoreError, TellsOfBilling, Word};

use super::billing_store::{on_a_plan, save};
use super::cloud_store::theirs;
use super::server_store::ours;
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};

/// The team's plan, on.
fn on() -> TeamBilling {
    on_a_plan(ours().as_str(), 3)
}

/// The same plan once it lapsed.
fn lapsed() -> TeamBilling {
    TeamBilling { standing: PlanStanding::Lapsed, ends_at_period_end: true, ..on() }
}

/// `billing` saved with `word`, under its team's billing lock.
async fn telling<S: TellsOfBilling<A>, A>(
    (store, log): &(S, A),
    billing: &TeamBilling,
    word: &Word,
) -> Result<(), BillingStoreError> {
    let lock = store.lock_billing(&billing.team).await.unwrap();
    let saved = store.save_billing_telling(log, &lock, billing, word).await;
    store.unlock_billing(lock).await;
    saved
}

async fn kept(store: &impl BillingStore) -> Option<TeamBilling> {
    store.billing(&ours()).await.unwrap()
}

/// `StepToldMC.must-fail-split.cfg`, of a team's first plan and of one it had.
pub async fn a_plan_that_moves_has_its_entry_right_after_it<S, A>(both: &(S, A))
where
    S: TellsOfBilling<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    confirmed(log).await;
    telling(both, &on(), &word(7, "on")).await.unwrap();
    assert_eq!((said(log).await, kept(store).await), (vec!["on".to_owned()], Some(on())));
    telling(both, &lapsed(), &Word::mailed(entry(8, "lapsed"))).await.unwrap();
    assert_eq!(said(log).await, ["on", "lapsed"]);
    assert_eq!(mailed_by(log, 8).await, ["lapsed"], "and its mail");
    assert_eq!(kept(store).await, Some(lapsed()), "all that `save_billing` does");
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_plan_saved_under_another_teams_lock_is_refused_and_tells_nobody<S, A>((store, log): &(S, A))
where
    S: TellsOfBilling<A>,
    A: ActivityStore + AlertStore,
{
    save(store, &on()).await;
    let lock = store.lock_billing(&theirs()).await.unwrap();
    store.save_billing_telling(log, &lock, &lapsed(), &word(7, "lapsed")).await.unwrap_err();
    store.unlock_billing(lock).await;
    assert_eq!(kept(store).await, Some(on()));
    assert!(said(log).await.is_empty());
}

/// So that the event handled again finds the step still to be taken, and tells of it.
pub async fn a_plan_stays_as_it_was_when_the_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: TellsOfBilling<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    confirmed(log).await;
    telling(both, &on(), &unwritable(7, "lost")).await.unwrap_err();
    assert_eq!(kept(store).await, None, "a first plan too");
    save(store, &on()).await;
    telling(both, &lapsed(), &unwritable(7, "lost")).await.unwrap_err();
    assert_eq!(kept(store).await, Some(on()));
    assert!(said(log).await.is_empty(), "no half of a word is kept");
    telling(both, &lapsed(), &word(8, "lapsed")).await.unwrap();
    assert_eq!((said(log).await, kept(store).await), (vec!["lapsed".to_owned()], Some(lapsed())));
}

#[macro_export]
macro_rules! tells_of_billing_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_billing_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_billing_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_billing_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_billing_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_billing_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_billing; $($how)+;
            a_plan_that_moves_has_its_entry_right_after_it,
            a_plan_saved_under_another_teams_lock_is_refused_and_tells_nobody,
            a_plan_stays_as_it_was_when_the_word_cannot_be_written);
    };
}
