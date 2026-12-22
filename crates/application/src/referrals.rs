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
}

impl From<weft_ports::BillingStoreError> for ReferralError {
    fn from(error: weft_ports::BillingStoreError) -> Self {
        match error {
            weft_ports::BillingStoreError::Unavailable(detail) => Self::BillingStore(detail),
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
        // Written before Stripe is asked: it takes one amount for the referral's key, whichever invoice a try is for.
        let settled = self
            .referrals
            .settle_award(&pending.id, credit_for(invoice.amount_paid), self.clock.now())
            .await?;
        let Some(pending) = settled.filter(|referral| referral.standing == ReferralStanding::Pending) else {
            return Ok(None);
        };
        let Some(tx) = self.given(&referrer_team, &pending).await? else { return Ok(None) };
        let Some(credited) = self.referrals.mark_credited(&pending.id, &tx, self.clock.now()).await? else {
            // Another delivery already credited: it was the one credit there is under the key.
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

    /// The credit for `referral` on `team`'s balance: given now, or by an earlier try whose record of it was lost. Which
    /// customer it is asked for is kept first (`specs/tla/ReferralCredit.tla`): the team may be billed as another by the
    /// next try, which would not find it there. `None` once another delivery has marked it credited.
    async fn given(&self, team: &TeamId, referral: &Referral) -> Result<Option<String>, ReferralError> {
        let mut gone = None;
        loop {
            let billed = self.customer(team, gone.as_deref()).await?;
            let kept = self.referrals.credit_to(&referral.id, &billed, gone.as_deref()).await?;
            let Some(customer) = kept else { return Ok(None) };
            match self.credit(&customer, referral).await {
                // Stripe has it no more: another is made, once.
                Err(BillingError::NoCustomer(_)) if gone.is_none() => gone = Some(customer),
                tx => return Ok(Some(tx?)),
            }
        }
    }

    /// Credits `customer` for `referral`, once however often it is asked: the key is the referral's and the customer's,
    /// as Stripe takes one again only for the same customer.
    async fn credit(&self, customer: &str, referral: &Referral) -> Result<String, BillingError> {
        let key = format!("{}-{customer}", referral.id);
        let description = format!("Weft referral: {} signed up", referral.referred_login);
        self.stripe.credit_balance(customer, referral.amount_cents, &key, &description).await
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
