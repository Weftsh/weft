//! The pass over the referrals that still wait for their credit (decision 0198): Stripe is asked whether the referred
//! team has paid, as the event that says so may never arrive (`specs/tla/ReferralReward.tla`, `must-fail-lost`). The
//! credit is given as the event gives it, by `ReferralRewards::on_paid_invoice`.
//!
//! In two parts, whom to ask about next and asking about one, so that the caller can limit the time of each. When each
//! was last taken is kept on the referral, before Stripe is asked (`specs/tla/ReferralPass.tla`).

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::{Referral, TeamId};
use weft_ports::{BillingProvider, BillingStore, Clock, ReferralStore};

use crate::billing_stripe::whose;
use crate::referrals::{Awarded, PaidInvoice, ReferralError, ReferralRewards};
use crate::stripe_events::NotHandled;

/// How long after a referral was taken it is taken again, whatever came of asking about it.
const AGAIN_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// The most referrals given at a time.
const MOST_A_PASS: usize = 10;

impl<R, B, P, C> ReferralRewards<'_, R, B, P, C>
where
    R: ReferralStore,
    B: BillingStore,
    P: BillingProvider,
    C: Clock + ?Sized,
{
    /// Takes the pending referrals to ask about now: those never asked about first, then the one asked about longest ago,
    /// and none twice within a day, whichever control plane asks and however often one starts again.
    pub async fn take_waiting(&self) -> Result<Vec<Referral>, NotHandled> {
        let taken = self.referrals.take_waiting(self.clock.now(), AGAIN_AFTER, MOST_A_PASS).await;
        Ok(taken.map_err(ReferralError::from)?)
    }

    /// Credits whoever referred `referral`'s team if that team has paid, or `None` when there is nothing to award.
    pub async fn look(&self, referral: &Referral) -> Result<Option<Awarded>, NotHandled> {
        let Some(invoice) = self.first_paid(&referral.referred_team).await? else { return Ok(None) };
        Ok(self.on_paid_invoice(&invoice).await?)
    }

    /// The first invoice of more than $0 that `team` paid Weft. Its customer may have paid for something else in the
    /// same Stripe account, which is passed over. No lock is held while Stripe is asked.
    async fn first_paid(&self, team: &TeamId) -> Result<Option<PaidInvoice>, ReferralError> {
        let Some(customer) = self.billing.billing(team).await?.and_then(|billing| billing.customer) else {
            return Ok(None);
        };
        // Whose a subscription is does not change: one that is not the team's is asked about once.
        let mut others = BTreeSet::new();
        for invoice in self.stripe.paid_invoices(&customer).await?.into_iter().filter(|paid| paid.cents > 0) {
            if let Some(subscription) = &invoice.subscription {
                if others.contains(subscription) {
                    continue;
                }
                if whose(self.stripe, subscription).await?.as_ref() != Some(team) {
                    others.insert(subscription.clone());
                    continue;
                }
            }
            return Ok(Some(PaidInvoice {
                subscription: invoice.subscription,
                customer: Some(customer),
                amount_paid: i64::try_from(invoice.cents).unwrap_or(i64::MAX),
            }));
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "referral_pass_tests.rs"]
mod tests;
