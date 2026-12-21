//! What changes a team's plan, each under the team's billing lock (decision 0087): a checkout, which gives the
//! team one link and one subscription however often it is asked (`specs/tla/Checkout.tla`); a prompt from Stripe's
//! webhook, which reads the subscription from Stripe as it is now and stores that, never the event's own copy
//! (`specs/tla/PlanStanding.tla`); and the half-minute pass that keeps each plan's quantity to its servers.

use weft_domain::billing::{is_over, monthly, quantity};
use weft_domain::discounted;
use weft_domain::{Activity, PlanStanding, TeamBilling, TeamId};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, BillingStore, CheckoutSession, CheckoutState, Clock,
    CloudStore, DeploymentStore, NewCheckout, ProjectStore, ServerStore, Subscription,
};

use crate::billing::{Billing, PlanError, PlanMoved, STRIPE, unavailable};

/// `1 server, $5.00 a month`.
pub fn plan_words(servers: u64) -> String {
    plan_words_discounted(servers, &[])
}

/// `1 server, $5.00 a month`, or with discounts still running on the subscription, what a month costs after them
/// and what they are: `2 servers, $0.00 a month (100% off forever)`.
pub fn plan_words_discounted(servers: u64, discounts: &[weft_domain::Discount]) -> String {
    let plural = if servers == 1 { "" } else { "s" };
    let price = discounted(&monthly(servers), discounts).words();
    if discounts.is_empty() {
        format!("{servers} server{plural}, {price} a month")
    } else {
        format!("{servers} server{plural}, {price} a month ({})", weft_domain::discount_words(discounts))
    }
}

/// What a checkout answered: a link to pay at, or that the plan is on already (a session paid since).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checkout {
    Pay(String),
    On,
}

/// What Stripe's webhook named: a checkout session, or a subscription. Only a prompt: what is stored is read from
/// Stripe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    Session(String),
    Subscription(String),
}

/// Where Stripe says `read` stands. A status Weft does not know is refused, so what was stored stands until Weft knows
/// it: read as lapsed it would stop a team that pays, and let it pay for a second plan.
fn standing_of(read: &Subscription) -> Result<PlanStanding, PlanError> {
    PlanStanding::from_stripe(&read.status).ok_or_else(|| {
        PlanError::Refused(format!(
            "Stripe says subscription {} is {:?}, a standing Weft does not know: what it knew before stands",
            read.id, read.status
        ))
    })
}

/// A team's plan as a prompt or a pass left it, and what it moved to, if anything a person is told of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub billing: TeamBilling,
    pub moved: Option<PlanMoved>,
}

impl<B, P, S, Cl, Pr, D, A, C> Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: BillingStore,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    /// Whether the operator's price is the plan, as Weft shows it: checked as the control plane starts.
    pub async fn price_is_the_plan(&self) -> Result<bool, PlanError> {
        Ok(self.stripe.price(self.price).await?.is_the_plan())
    }

    /// A link to pay for the plan at, under the team's billing lock.
    pub async fn checkout(&self, team: &TeamId, promo_code: Option<&str>) -> Result<Checkout, PlanError> {
        let lock = self.store.lock_billing(team).await?;
        let answer = self.checkout_held(&lock, team, promo_code).await;
        self.store.unlock_billing(lock).await;
        answer
    }

    async fn checkout_held(
        &self,
        lock: &B::BillingLock,
        team: &TeamId,
        promo_code: Option<&str>,
    ) -> Result<Checkout, PlanError> {
        let promo_code = promo_code.map(str::trim).filter(|s| !s.is_empty());
        let mut billing = self.billing(team).await?;
        if billing.standing.is_on() {
            return Err(PlanError::AlreadyOn);
        }
        if let Some(id) = billing.checkout.clone() {
            let kept = match self.stripe.checkout(&id).await {
                Ok(CheckoutSession { state: CheckoutState::Open, url: Some(url), .. })
                    if promo_code.is_none() =>
                {
                    return Ok(Checkout::Pay(url));
                }
                // A code goes on a session as it is made. The link given before is ended first, or each could be paid
                // at, for two plans.
                Ok(CheckoutSession { state: CheckoutState::Open, .. }) => {
                    self.stripe.expire_checkout(&id).await
                }
                read => read,
            };
            match kept {
                Ok(done) if done.state == CheckoutState::Complete => {
                    if let Some(subscription) = done.subscription {
                        let read = self.stripe.subscription(&subscription).await?;
                        billing = self.keep(lock, billing, read).await?.billing;
                        if billing.standing.is_on() {
                            return Ok(Checkout::On);
                        }
                    }
                }
                Ok(_) | Err(BillingError::NotFound(_)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        if billing.standing == PlanStanding::Incomplete {
            return Err(PlanError::Refused(
                "the last checkout's first payment has not gone through yet: try again in a minute"
                    .to_owned(),
            ));
        }
        if let Some(subscription) = billing.subscription.clone() {
            let read = self.stripe.subscription(&subscription).await?;
            if standing_of(&read)?.is_on() {
                self.keep(lock, billing, read).await?;
                return Err(PlanError::AlreadyOn);
            }
            // Paying would bring it back beside the new one, so it goes first.
            if !is_over(&read.status) {
                self.stripe.cancel(&subscription).await?;
            }
        }
        if !self.price_is_the_plan().await? {
            return Err(PlanError::Refused(format!(
                "{} is not the plan: $5.00 a month for 2 servers and $3.00 for each after, graduated",
                self.price
            )));
        }
        let quantity = quantity(self.connected(team).await?);
        let session = self
            .stripe
            .start_checkout(&NewCheckout {
                team: team.clone(),
                price: self.price.to_owned(),
                quantity,
                customer: billing.customer.clone(),
                promo_code: promo_code.map(str::to_owned),
                success_url: self.paid_url.to_owned(),
                cancel_url: self.return_url.to_owned(),
            })
            .await?;
        billing.checkout = Some(session.id.clone());
        self.store.save_billing(lock, &billing).await?;
        session
            .url
            .map(Checkout::Pay)
            .ok_or_else(|| PlanError::Refused("Stripe gave no link to pay at".to_owned()))
    }

    /// A webhook's prompt: the team's plan read from Stripe as it is now, under the team's lock, and stored. `None`
    /// for what this control plane did not make (no team, or another subscription than the team's).
    pub async fn prompt(&self, prompt: &Prompt) -> Result<Option<Kept>, PlanError> {
        let named = match prompt {
            Prompt::Session(id) => match self.stripe.checkout(id).await {
                Ok(session) => session.team.zip(session.subscription),
                Err(BillingError::NotFound(_) | BillingError::NotOurs(_)) => None,
                Err(error) => return Err(error.into()),
            },
            Prompt::Subscription(id) => match self.stripe.subscription(id).await {
                Ok(subscription) => subscription.team.map(|team| (team, id.clone())),
                Err(BillingError::NotFound(_) | BillingError::NotOurs(_)) => None,
                Err(error) => return Err(error.into()),
            },
        };
        let Some((team, subscription)) = named else { return Ok(None) };
        let lock = self.store.lock_billing(&team).await?;
        let kept = self.prompt_held(&lock, &team, &subscription).await;
        self.store.unlock_billing(lock).await;
        kept
    }

    async fn prompt_held(
        &self,
        lock: &B::BillingLock,
        team: &TeamId,
        subscription: &str,
    ) -> Result<Option<Kept>, PlanError> {
        let billing = self.billing(team).await?;
        let read = match self.stripe.subscription(subscription).await {
            Ok(read) => read,
            Err(BillingError::NotFound(_) | BillingError::NotOurs(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if read.team.as_ref() != Some(team) {
            return Ok(None);
        }
        let current = billing.subscription.as_deref() == Some(subscription);
        // A new subscription becomes the team's only while it has none on: a late word of an old one, ended
        // since, never replaces the plan that followed it.
        let standing = standing_of(&read)?;
        let new = !billing.standing.is_on()
            && matches!(standing, PlanStanding::Active | PlanStanding::PastDue | PlanStanding::Incomplete);
        if !current && !new && standing.is_on() {
            self.says_paid_twice(&billing, &read).await?;
        }
        if !(current || new) {
            return Ok(None);
        }
        self.keep(lock, billing, read).await.map(Some)
    }

    /// A second subscription of the team's, paid for beside the plan it is on: Weft follows one, so the team is told
    /// of the other, which only a person may end, as money was taken for it.
    async fn says_paid_twice(&self, billing: &TeamBilling, other: &Subscription) -> Result<(), PlanError> {
        let on = billing.subscription.as_deref().unwrap_or("another");
        let entry = Activity {
            team: billing.team.clone(),
            at: self.now(),
            by: STRIPE.to_owned(),
            what: "a second plan is being paid for: ask for it to be cancelled and refunded".to_owned(),
            why: format!("Stripe says subscription {} is {} beside {on}", other.id, other.status),
            done: false,
        };
        self.activity.record(entry).await.map_err(unavailable)
    }

    /// Stores what Stripe says of `read` as the team's plan, and logs what it moved to.
    async fn keep(
        &self,
        lock: &B::BillingLock,
        before: TeamBilling,
        read: Subscription,
    ) -> Result<Kept, PlanError> {
        let standing = standing_of(&read)?;
        let billing = TeamBilling {
            team: before.team.clone(),
            customer: Some(read.customer.clone()).filter(|c| !c.is_empty()).or(before.customer.clone()),
            subscription: Some(read.id.clone()),
            item: read.item.clone(),
            standing,
            quantity: read.quantity,
            period_end: read.period_end,
            ends_at_period_end: read.ends_at_period_end,
            checkout: before.checkout.clone(),
            discounts: read.discounts.clone(),
        };
        self.store.save_billing(lock, &billing).await?;
        let moved = PlanMoved::between(before.standing, standing);
        if let Some(moved) = moved {
            let what = match moved {
                PlanMoved::Started => format!("plan on: {}", plan_words(read.quantity)),
                PlanMoved::Lapsed => "plan lapsed: new deploys and servers wait for a card".to_owned(),
                PlanMoved::Declined => "the last payment failed: Stripe is trying again".to_owned(),
            };
            let why = format!("Stripe says subscription {} is {}", read.id, read.status);
            let entry = Activity {
                team: billing.team.clone(),
                at: self.now(),
                by: STRIPE.to_owned(),
                what,
                why,
                done: true,
            };
            self.activity.record(entry).await.map_err(unavailable)?;
        }
        Ok(Kept { billing, moved })
    }

    /// Every team whose plan is on, with its quantity brought to its connected servers under its lock, Stripe
    /// prorating the change: what was set, or why not, team by team. One team that cannot be counted ends no other's.
    pub async fn pass(&self) -> Result<Vec<(TeamId, Result<u64, PlanError>)>, PlanError> {
        let mut set = Vec::new();
        for billing in self.store.billings().await? {
            let team = billing.team.clone();
            if let Some(answer) = self.follow(&billing).await.transpose() {
                set.push((team, answer));
            }
        }
        Ok(set)
    }

    /// The quantity of `billing`'s team, set under its lock when it is not its count.
    async fn follow(&self, billing: &TeamBilling) -> Result<Option<u64>, PlanError> {
        let team = &billing.team;
        if !billing.standing.is_on() || billing.quantity == quantity(self.connected(team).await?) {
            return Ok(None);
        }
        let lock = self.store.lock_billing(team).await?;
        let answer = self.follow_held(&lock, team).await;
        self.store.unlock_billing(lock).await;
        answer
    }

    /// The team's quantity, set to its count as read under its lock; `None` when it already was, or is off.
    async fn follow_held(&self, lock: &B::BillingLock, team: &TeamId) -> Result<Option<u64>, PlanError> {
        let billing = self.billing(team).await?;
        let wanted = quantity(self.connected(team).await?);
        let (Some(subscription), Some(item)) = (billing.subscription.clone(), billing.item.clone()) else {
            return Ok(None);
        };
        if !billing.standing.is_on() || billing.quantity == wanted {
            return Ok(None);
        }
        let read = self.stripe.set_quantity(&subscription, &item, wanted).await?;
        self.keep(lock, billing, read).await?;
        Ok(Some(wanted))
    }
}
