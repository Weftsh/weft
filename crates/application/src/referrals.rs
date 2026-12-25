//! Referral codes, signup attribution, and Stripe rewards (decision 0198).

use weft_domain::{
    GitHubLogin, Referral, ReferralCode, ReferralStanding, ReferralStats, TeamBilling, TeamId, credit_for,
    is_referral_code, is_self_referral, mint_code, reward_cents, share_link,
};
use weft_ports::{
    BillingError, BillingProvider, BillingStore, Clock, Ids, ReferralStore, ReferralStoreError, Tokens,
};

use crate::billing_stripe::whose;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReferralError {
    #[error("{0}")]
    Store(#[from] ReferralStoreError),
    #[error("{0}")]
    Billing(#[from] BillingError),
    #[error("billing is unavailable: {0}")]
    BillingStore(String),
    #[error("too much is changing this team's plan at once: try again in a moment")]
    Busy,
}

impl From<weft_ports::BillingStoreError> for ReferralError {
    fn from(error: weft_ports::BillingStoreError) -> Self {
        match error {
            weft_ports::BillingStoreError::Unavailable(detail) => Self::BillingStore(detail),
            weft_ports::BillingStoreError::Busy => Self::Busy,
        }
    }
}

/// What the Referrals tab and `referrals.show` answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferralShown {
    pub code: String,
    pub link: String,
    pub stats: ReferralStats,
}

/// Use cases over referral codes and rewards.
#[derive(Debug)]
pub struct Referrals<'a, S, T: ?Sized, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub tokens: &'a T,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: ReferralStore, T: Tokens + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Referrals<'_, S, T, I, C> {
    /// The person's code, minting one when they have none yet.
    pub async fn ensure_code(&self, login: &GitHubLogin) -> Result<ReferralCode, ReferralError> {
        if let Some(existing) = self.store.code_for(login).await? {
            return Ok(existing);
        }
        let code = ReferralCode {
            login: login.clone(),
            code: mint_code(self.tokens.issue().as_bytes()),
            created_at: self.clock.now(),
        };
        Ok(self.store.ensure_code(&code).await?)
    }

    /// What the person sees on the Referrals tab.
    pub async fn show(&self, login: &GitHubLogin) -> Result<ReferralShown, ReferralError> {
        let code = self.ensure_code(login).await?;
        let listed = self.store.referrals_of(login).await?;
        Ok(ReferralShown {
            code: code.code.clone(),
            link: share_link(&code.code),
            stats: ReferralStats::from_referrals(&listed),
        })
    }

    /// Attributes `referred`'s new team to the owner of `code`, or does nothing for self/invalid/missing codes.
    /// Answers the kept referral when one was attributed (new or already there).
    pub async fn attribute(
        &self,
        code: Option<&str>,
        referred: &GitHubLogin,
        team: &TeamId,
    ) -> Result<Option<Referral>, ReferralError> {
        let Some(raw) = code.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !is_referral_code(raw) {
            return Ok(None);
        }
        let Some(owner) = self.store.by_code(raw).await? else {
            return Ok(None);
        };
        if is_self_referral(&owner.login, referred) {
            return Ok(None);
        }
        // Ensure the referred person also has a code of their own for later sharing.
        let _ = self.ensure_code(referred).await?;
        let referral = Referral {
            id: self.ids.next("rfr"),
            referrer: owner.login,
            referred_team: team.clone(),
            referred_login: referred.clone(),
            code: owner.code,
            standing: ReferralStanding::Pending,
            amount_cents: reward_cents(),
            award_customer: None,
            award_moved_to: None,
            stripe_balance_tx: None,
            created_at: self.clock.now(),
            credited_at: None,
        };
        Ok(Some(self.store.attribute(referral).await?))
    }
}

/// Awards a pending referral when a Stripe invoice with `amount_paid > 0` lands for the referred team.
pub struct ReferralRewards<'a, R, B, P, C: ?Sized> {
    pub referrals: &'a R,
    pub billing: &'a B,
    pub stripe: &'a P,
    pub clock: &'a C,
}

impl<R, B, P, C: ?Sized> std::fmt::Debug for ReferralRewards<'_, R, B, P, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReferralRewards").finish_non_exhaustive()
    }
}

/// What Stripe's word of a paid invoice says: whose it is, by the subscription it is for and the customer who paid it,
/// and the cents it collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaidInvoice {
    pub subscription: Option<String>,
    pub customer: Option<String>,
    pub amount_paid: i64,
}

/// What awarding did, for analytics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Awarded {
    pub referrer_team: TeamId,
    pub referred_team: TeamId,
    pub amount_cents: u64,
    pub stripe_balance_tx: String,
}

impl<R, B, P, C> ReferralRewards<'_, R, B, P, C>
where
    R: ReferralStore,
    B: BillingStore,
    P: BillingProvider,
    C: Clock + ?Sized,
{
    /// Credits the referrer for a paid invoice of a team they referred, or `None` when there is nothing to award.
    pub async fn on_paid_invoice(&self, invoice: &PaidInvoice) -> Result<Option<Awarded>, ReferralError> {
        if invoice.amount_paid <= 0 {
            return Ok(None);
        }
        let Some(payer) = self.payer(invoice).await? else {
            return Ok(None);
        };
        let Some(pending) = self.referrals.referral_for_team(&payer).await? else {
            return Ok(None);
        };
        if pending.standing != ReferralStanding::Pending {
            return Ok(None);
        }
        let referrer_team = TeamId::own(&pending.referrer);
        let current = self.customer(&referrer_team, None).await?;
        // Written before Stripe is asked: it takes one amount and one customer for the referral's key, whichever invoice
        // a try is for.
        let settled = self
            .referrals
            .settle_award(&pending.id, &current, credit_for(invoice.amount_paid), self.clock.now())
            .await?;
        let Some(pending) = settled.filter(|referral| referral.standing == ReferralStanding::Pending) else {
            return Ok(None);
        };
        let tx = match self.credit(&pending, &current).await {
            Err(BillingError::NoCustomer(_)) => {
                let gone = pending.credit_customer().unwrap_or(&current);
                let next = self.customer(&referrer_team, Some(gone)).await?;
                // Written before it is credited, as the first one is. Another try may have written one already.
                let moved = self.referrals.move_award(&pending.id, gone, &next).await?;
                let Some(moved) = moved.filter(|referral| referral.standing == ReferralStanding::Pending)
                else {
                    return Ok(None);
                };
                self.credit(&moved, &next).await?
            }
            tx => tx?,
        };
        let Some(credited) = self.referrals.mark_credited(&pending.id, &tx, self.clock.now()).await? else {
            // Another try marked it first, with the same credit.
            return Ok(None);
        };
        Ok(Some(Awarded {
            referrer_team,
            referred_team: credited.referred_team,
            amount_cents: credited.amount_cents,
            stripe_balance_tx: tx,
        }))
    }

    /// The team that paid `invoice`: the one its subscription was made for, asked of Stripe. A first payment's events
    /// come in no set order, and until another of them is handled no team here has its customer. An invoice for no
    /// subscription is its customer's.
    async fn payer(&self, invoice: &PaidInvoice) -> Result<Option<TeamId>, ReferralError> {
        if let Some(subscription) = &invoice.subscription {
            return Ok(whose(self.stripe, subscription).await?);
        }
        let Some(customer) = &invoice.customer else { return Ok(None) };
        Ok(self.billing.billing_for_customer(customer).await?.map(|billing| billing.team))
    }

    /// The one credit for `referral`, found or made: on the customer written for it, `NoCustomer` once Stripe has that
    /// one no more. The key stops a second one while a first is on its way, and the look once Stripe forgot the key
    /// (`specs/tla/ReferralReward.tla`). No lock is held: one would be let go of while the credit is on its way.
    ///
    /// The release before credited the referrer's `current` customer, whoever was written: it is looked at as well, and
    /// never sent anything.
    async fn credit(&self, referral: &Referral, current: &str) -> Result<String, BillingError> {
        let customer = referral.credit_customer().unwrap_or(current);
        // Every release has sent these words, and a person is referred once: they tell the credit from any other.
        let description = format!("Weft referral: {} signed up", referral.referred_login);
        if let Some(made) = self.made(customer, &description).await? {
            return Ok(made);
        }
        if current != customer {
            match self.made(current, &description).await {
                Ok(Some(made)) => return Ok(made),
                Ok(None) | Err(BillingError::NoCustomer(_)) => {}
                Err(error) => return Err(error),
            }
        }
        self.stripe
            .credit_balance(customer, referral.amount_cents, &referral.credit_key(), &description)
            .await
    }

    /// The credit `customer` was given with `description`, if there is one.
    async fn made(&self, customer: &str, description: &str) -> Result<Option<String>, BillingError> {
        let credits = self.stripe.credits(customer).await?;
        Ok(credits
            .into_iter()
            .find(|made| made.description.as_deref() == Some(description))
            .map(|made| made.id))
    }

    /// The Stripe customer `team`'s credit goes to, which is not `gone`, one Stripe has no more.
    async fn customer(&self, team: &TeamId, gone: Option<&str>) -> Result<String, ReferralError> {
        let lock = self.billing.lock_billing(team).await?;
        let customer = self.customer_held(&lock, team, gone).await;
        self.billing.unlock_billing(lock).await;
        customer
    }

    /// The customer kept for `team`, or one made and kept if it has none, under its billing lock: read before it, a
    /// plan the team paid for as Stripe answered would be written over (`specs/tla/PlanStanding.tla`).
    async fn customer_held(
        &self,
        lock: &B::BillingLock,
        team: &TeamId,
        gone: Option<&str>,
    ) -> Result<String, ReferralError> {
        let kept = self.billing.billing(team).await?;
        let mut billing = kept.unwrap_or_else(|| TeamBilling::new(team.clone()));
        if let Some(customer) = billing.customer.as_ref().filter(|kept| Some(kept.as_str()) != gone) {
            return Ok(customer.clone());
        }
        let customer = self.stripe.make_customer(team, gone).await?;
        billing.customer = Some(customer.clone());
        self.billing.save_billing(lock, &billing).await?;
        Ok(customer)
    }
}

#[cfg(test)]
#[path = "referrals_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "referrals_once_tests.rs"]
mod once_tests;
