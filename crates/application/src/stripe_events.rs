//! What Stripe's webhook brings (decision 0087, `specs/tla/PlanStanding.tla`): an event is kept before the webhook is
//! answered, and handled after. Nothing is asked of Stripe and no billing lock is waited for before the answer, as
//! Stripe hangs up on one that takes long. After it Stripe sends the event no more, so one that could not be handled is
//! tried again until it is.
//!
//! Handling an event twice does no more than once: a plan is read as it is now and stored under the team's lock, and a
//! referral is credited once however often it is asked.

use weft_domain::billing::{STRIPE_EVENT_LEASE, StripeObject, stripe_retry_after};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, BillingStore, Clock, CloudStore, DeploymentStore,
    ProjectStore, ReferralStore, ServerStore, StripeEvent, StripeEventStore, TakenEvent,
};

use crate::billing::{Billing, PlanError};
use crate::billing_stripe::{Kept, Prompt};
use crate::referrals::{Awarded, PaidInvoice, ReferralError, ReferralRewards};

/// What handling an event did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handled {
    /// A team's plan was read and kept.
    Plan(Kept),
    /// Whoever referred the team that paid was credited.
    Credited(Awarded),
    /// It is about nothing of Weft's, or says nothing new.
    Nothing,
}

/// Why an event could not be handled, for the operator's log: none of Stripe's own words, which may name a customer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotHandled {
    #[error("the team's plan is being changed")]
    Busy,
    #[error("Stripe could not be reached")]
    Unreachable,
    #[error("Stripe refused, or answered what Weft does not know")]
    Refused,
    #[error("the database could not be asked")]
    Unavailable,
    #[error("it took too long")]
    TookTooLong,
}

impl From<PlanError> for NotHandled {
    fn from(error: PlanError) -> Self {
        match error {
            PlanError::Busy => Self::Busy,
            PlanError::Unreachable(_) => Self::Unreachable,
            PlanError::Unavailable(_) => Self::Unavailable,
            PlanError::Refused(_) | PlanError::NeedsPlan(_) | PlanError::AlreadyOn | PlanError::NoPlan => {
                Self::Refused
            }
        }
    }
}

impl From<ReferralError> for NotHandled {
    fn from(error: ReferralError) -> Self {
        match error {
            ReferralError::Busy => Self::Busy,
            ReferralError::Billing(BillingError::Unreachable(_)) => Self::Unreachable,
            ReferralError::Billing(_) => Self::Refused,
            ReferralError::Store(_) | ReferralError::BillingStore(_) => Self::Unavailable,
        }
    }
}

impl<B, P, S, Cl, Pr, D, A, C> Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: BillingStore + StripeEventStore,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    /// Keeps `event`, once however often it is delivered. Only then may Stripe be told that it arrived.
    pub async fn accept(&self, event: &StripeEvent) -> Result<(), PlanError> {
        let kept = self.store.keep_event(event, self.now()).await?;
        if !kept {
            // Already kept under another delivery: Stripe may still be told it arrived.
        }
        Ok(())
    }

    /// The next event to handle, nobody else's for `STRIPE_EVENT_LEASE`.
    pub async fn take(&self) -> Result<Option<TakenEvent>, PlanError> {
        Ok(self.store.take_event(self.now(), STRIPE_EVENT_LEASE).await?)
    }

    /// Does what `event` was sent for.
    pub async fn handle<R: ReferralStore>(
        &self,
        event: &StripeEvent,
        rewards: &ReferralRewards<'_, R, B, P, C>,
    ) -> Result<Handled, NotHandled> {
        let prompt = match event.about {
            StripeObject::Session => Prompt::Session(event.object.clone()),
            StripeObject::Subscription => Prompt::Subscription(event.object.clone()),
            StripeObject::Invoice => {
                let invoice = PaidInvoice {
                    subscription: event.subscription.clone(),
                    customer: event.customer.clone(),
                    amount_paid: event.amount_paid,
                };
                let awarded = rewards.on_paid_invoice(&invoice).await?;
                return Ok(awarded.map_or(Handled::Nothing, Handled::Credited));
            }
        };
        Ok(self.prompt(&prompt).await?.map_or(Handled::Nothing, Handled::Plan))
    }

    /// Notes `taken` as handled, or puts it off to be tried again.
    pub async fn end(&self, taken: &TakenEvent, handled: bool) -> Result<(), PlanError> {
        let now = self.now();
        if handled {
            self.store.settle_event(&taken.event.id, now).await?;
        } else {
            let due = now.plus(stripe_retry_after(taken.tries));
            self.store.put_off_event(taken, due).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "stripe_events_tests.rs"]
mod tests;
