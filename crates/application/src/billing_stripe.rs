//! What changes a team's plan, each under the team's billing lock (decision 0087): a checkout, which gives the
//! team one link and one subscription however often it is asked (`specs/tla/Checkout.tla`); a prompt from Stripe's
//! webhook, which reads the subscription from Stripe as it is now and stores that, never the event's own copy
//! (`specs/tla/PlanStanding.tla`).

use std::ops::ControlFlow;

use weft_domain::billing::{is_over, monthly, quantity};
use weft_domain::{Activity, PlanStanding, TeamBilling, TeamId, discounted, running};
use weft_ports::{
    ActivityStore, BillingError, BillingProvider, CheckoutSession, CheckoutState, Clock, CloudStore,
    DeploymentStore, Mail, NewCheckout, ProjectStore, ServerStore, Subscription, TellsOfBilling, Word,
};

use crate::billing::{Billing, PlanError, PlanMoved, STRIPE, unavailable};

/// `1 server, $5.00 a month`: the list price. What a team pays is [`plan_words_discounted`].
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

/// The team subscription `id` was made for, or `None` for one this control plane did not make.
pub(crate) async fn whose(stripe: &impl BillingProvider, id: &str) -> Result<Option<TeamId>, BillingError> {
    // ast-grep-ignore: subscription-read-and-not-kept -- asked only whose it is, to know which team's lock to take.
    match stripe.subscription(id).await {
        Ok(read) => Ok(read.team),
        Err(BillingError::NotFound(_) | BillingError::NotOurs(_)) => Ok(None),
        Err(error) => Err(error),
    }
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
    B: TellsOfBilling<A>,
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
            // As Stripe says it now: a plan that ended with its event lost is one to pay for again, not one that is on.
            billing = match self.reread(lock, billing).await {
                Ok(kept) if !kept.billing.standing.is_on() => kept.billing,
                Err(error @ PlanError::Unavailable(_)) => return Err(error),
                // On, or Stripe could not be asked: what was kept stands.
                Ok(_) | Err(_) => return Err(PlanError::AlreadyOn),
            };
        }
        if let Some(code) = promo_code {
            // Before the link given earlier is ended for one with the code: a mistyped one would leave the team neither.
            self.stripe.takes_code(code).await?;
        }
        let mut billing = match self.last_session(lock, billing, promo_code.is_some()).await? {
            ControlFlow::Break(answer) => return Ok(answer),
            ControlFlow::Continue(billing) => billing,
        };
        if billing.standing == PlanStanding::Incomplete {
            return Err(PlanError::Refused(
                "the last checkout's first payment has not gone through yet: try again in a minute"
                    .to_owned(),
            ));
        }
        self.end_last_plan(lock, &billing).await?;
        if !self.price_is_the_plan().await? {
            return Err(PlanError::Refused(format!(
                "{} is not the plan: $5.00 a month for 2 servers and $3.00 for each after, graduated",
                self.price
            )));
        }
        let quantity = quantity(self.connected(team).await?);
        let mut asked = NewCheckout {
            team: team.clone(),
            price: self.price.to_owned(),
            quantity,
            customer: billing.customer.clone(),
            promo_code: promo_code.map(str::to_owned),
            success_url: self.paid_url.to_owned(),
            cancel_url: self.return_url.to_owned(),
        };
        let session = match self.stripe.start_checkout(&asked).await {
            // Deleted at Stripe, which makes another as the person pays.
            Err(BillingError::NoCustomer(_)) if asked.customer.is_some() => {
                asked.customer = None;
                billing.customer = None;
                self.stripe.start_checkout(&asked).await?
            }
            session => session?,
        };
        billing.checkout = Some(session.id.clone());
        self.store.save_billing(lock, &billing).await?;
        session
            .url
            .map(Checkout::Pay)
            .ok_or_else(|| PlanError::Refused("Stripe gave no link to pay at".to_owned()))
    }

    /// What became of the session the team was last given: one still open is the link to pay at, one that was paid is its
    /// plan, and otherwise the team's billing as it stands goes on to a new one.
    async fn last_session(
        &self,
        lock: &B::BillingLock,
        billing: TeamBilling,
        with_code: bool,
    ) -> Result<ControlFlow<Checkout, TeamBilling>, PlanError> {
        let Some(id) = &billing.checkout else { return Ok(ControlFlow::Continue(billing)) };
        let last = match self.stripe.checkout(id).await {
            Ok(CheckoutSession { state: CheckoutState::Open, url: Some(url), .. }) if !with_code => {
                return Ok(ControlFlow::Break(Checkout::Pay(url)));
            }
            // A code goes on a session as it is made. The link given before is ended first, or each could be paid at, for
            // two plans.
            Ok(CheckoutSession { state: CheckoutState::Open, .. }) => self.stripe.expire_checkout(id).await,
            read => read,
        };
        let paid = match last {
            Ok(last) if last.state == CheckoutState::Complete => last.subscription,
            Ok(_) | Err(BillingError::NotFound(_)) => None,
            Err(error) => return Err(error.into()),
        };
        let Some(subscription) = paid else { return Ok(ControlFlow::Continue(billing)) };
        let read = self.stripe.subscription(&subscription).await?;
        let billing = self.keep(lock, billing, read).await?.billing;
        let on = billing.standing.is_on();
        Ok(if on { ControlFlow::Break(Checkout::On) } else { ControlFlow::Continue(billing) })
    }

    /// Sees the plan the team had over at Stripe before it is sold another: paying would bring it back beside the new one.
    async fn end_last_plan(&self, lock: &B::BillingLock, billing: &TeamBilling) -> Result<(), PlanError> {
        let Some(subscription) = &billing.subscription else { return Ok(()) };
        let read = match self.stripe.subscription(subscription).await {
            Ok(read) => read,
            // Another account's, or made in its test mode. The plan is off here, so nobody pays for it either.
            Err(BillingError::NotFound(_)) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        if standing_of(&read)?.is_on() {
            self.keep(lock, billing.clone(), read).await?;
            return Err(PlanError::AlreadyOn);
        }
        if !is_over(&read.status) {
            self.stripe.cancel(subscription).await?;
        }
        Ok(())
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
            Prompt::Subscription(id) => whose(self.stripe, id).await?.map(|team| (team, id.clone())),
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

    /// The plan in `billing`, on as far as Weft knows, read from Stripe as it is now and kept.
    pub(crate) async fn reread(
        &self,
        lock: &B::BillingLock,
        billing: TeamBilling,
    ) -> Result<Kept, PlanError> {
        let Some(subscription) = billing.subscription.as_deref() else {
            return Ok(Kept { billing, moved: None });
        };
        let read = self.stripe.subscription(subscription).await?;
        self.keep(lock, billing, read).await
    }

    /// Stores all that Stripe says of `read` as the team's plan, when it is not what is stored, and says what it moved to
    /// in the same step (`specs/tla/StepTold.tla`): a move the log cannot tell of waits until this is handled again.
    pub(crate) async fn keep(
        &self,
        lock: &B::BillingLock,
        before: TeamBilling,
        read: Subscription,
    ) -> Result<Kept, PlanError> {
        let standing = standing_of(&read)?;
        // A plan that ended says nothing of who pays next: its customer may be gone, and another kept since.
        let theirs = standing.is_on() || before.customer.is_none();
        let customer = Some(read.customer.clone()).filter(|customer| theirs && !customer.is_empty());
        let billing = TeamBilling {
            team: before.team.clone(),
            customer: customer.or(before.customer.clone()),
            subscription: Some(read.id.clone()),
            item: read.item.clone(),
            standing,
            quantity: read.quantity,
            period_end: read.period_end,
            ends_at_period_end: read.ends_at_period_end,
            checkout: before.checkout.clone(),
            discounts: read.discounts.clone(),
        };
        let moved = PlanMoved::between(before.standing, standing);
        if let Some(moved) = moved {
            let word = Word { entry: self.says_moved(&billing.team, moved, &read), mail: Mail::None };
            self.store.save_billing_telling(self.activity, lock, &billing, &word).await?;
        } else if billing != before {
            self.store.save_billing(lock, &billing).await?;
        }
        Ok(Kept { billing, moved })
    }

    /// What the activity log says of `team`'s plan that `moved` to what Stripe says of `read`.
    fn says_moved(&self, team: &TeamId, moved: PlanMoved, read: &Subscription) -> Activity {
        let what = match moved {
            PlanMoved::Started => {
                let discounts = running(&read.discounts, self.now());
                format!("plan on: {}", plan_words_discounted(read.quantity, &discounts))
            }
            PlanMoved::Lapsed => "plan lapsed: new deploys and servers wait for a card".to_owned(),
            PlanMoved::Declined => "the last payment failed: Stripe is trying again".to_owned(),
        };
        let why = format!("Stripe says subscription {} is {}", read.id, read.status);
        Activity { team: team.clone(), at: self.now(), by: STRIPE.to_owned(), what, why, done: true }
    }
}
