//! What a team is told as its plan starts, lapses or has a payment declined, written with the step it tells of
//! (`specs/tla/StepTold.tla`). Written after it, a store that failed in between left the plan moved and a team that never
//! learned why its deploys wait: the event handled again finds the standing as Stripe says it, and nothing to tell.

use std::future::Future;

use weft_domain::TeamBilling;

use crate::{BillingStore, BillingStoreError, Word};

/// A team's billing saved with the word that tells of it, by the store that keeps the billing. `A` is the activity log,
/// which it keeps too.
///
/// `save_billing_telling` saves `billing` as `BillingStore::save_billing` does, for a caller that holds that team's
/// billing lock, and writes `word`, which is of the same team, in the same step, both or neither: another team's lock is
/// refused and tells nobody, and a word that cannot be written leaves the billing as it was. That a step is told once is
/// the lock's doing: its holder read under it where the plan stood.
pub trait TellsOfBilling<A: ?Sized>: BillingStore {
    fn save_billing_telling(
        &self,
        activity: &A,
        lock: &Self::BillingLock,
        billing: &TeamBilling,
        word: &Word,
    ) -> impl Future<Output = Result<(), BillingStoreError>> + Send;
}
