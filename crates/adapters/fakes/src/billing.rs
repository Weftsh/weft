//! Stripe in memory (`FakeStripe`), which a test pays at and moves as Stripe would (decision 0087).

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::Mutex;
use std::task::Poll;

use weft_domain::{PriceTiers, TeamId};
use weft_ports::{
    BalanceCredit, BillingError, BillingProvider, CheckoutSession, CheckoutState, CollectedInvoice,
    NewCheckout, Subscription,
};

use crate::lock;

/// The id of the plan's price in a `FakeStripe`.
pub const PLAN_PRICE: &str = "price_plan";

/// Promotion codes a checkout can carry, and the discount each puts on the subscription it makes, as the Stripe
/// stand-in for browser tests has them.
fn promos() -> [(&'static str, weft_domain::Discount); 4] {
    let coupon =
        |name: &str, percent: Option<u32>, cents: Option<u64>, duration: &str| weft_domain::Discount {
            name: Some(name.to_owned()),
            percent_off: percent,
            amount_off: cents,
            currency: cents.map(|_| "usd".to_owned()),
            duration: duration.to_owned(),
            duration_in_months: None,
            ends_at: None,
        };
    [
        ("ADMINREMIX", coupon("AdminRemix 100% off", Some(10_000), None, "forever")),
        ("FIRSTMONTH", coupon("First month", Some(10_000), None, "once")),
        ("EARLY25", coupon("Early 25", Some(8_000), None, "forever")),
        ("TWOOFF", coupon("Two off", None, Some(200), "forever")),
    ]
}

#[derive(Debug, Default)]
pub(crate) struct Held {
    price: Option<PriceTiers>,
    sessions: BTreeMap<String, (NewCheckout, CheckoutSession)>,
    subscriptions: BTreeMap<String, Subscription>,
    customers: BTreeSet<String>,
    /// The customer made for each team, first and in the place of each that is gone.
    made_for: BTreeMap<(TeamId, Option<String>), String>,
    /// Whether making a customer waits once before it answers.
    slow: bool,
    /// Idempotency key → what was credited under it, and the balance transaction's id (decision 0198).
    balance_credits: BTreeMap<String, (Credited, String)>,
    /// Every credit made, oldest first, whether or not its key is still known.
    credits: Vec<(Credited, BalanceCredit)>,
    /// Every paid invoice and whose it is, in the order they were made.
    pub(crate) invoices: Vec<(String, CollectedInvoice)>,
    pub(crate) endpoints: crate::billing_events::Endpoints,
    next: u64,
}

impl Held {
    pub(crate) fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}_test_{}", self.next)
    }

    fn has_customer(&self, customer: &str) -> Result<(), BillingError> {
        if self.customers.contains(customer) {
            return Ok(());
        }
        Err(BillingError::NoCustomer(format!("No such customer: '{customer}'")))
    }
}

/// Whose balance a call credited, and by how many cents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credited {
    pub customer: String,
    pub cents: u64,
}

/// Stripe as a test sets it up: the plan's price under `PLAN_PRICE`, checkout sessions paid with `pay`,
/// subscriptions moved with `set_status`.
#[derive(Debug, Default)]
pub struct FakeStripe(pub(crate) Mutex<Held>);

impl FakeStripe {
    /// The price under `PLAN_PRICE` is `tiers` from now on, as an operator who made it wrong.
    pub fn price_is(&self, tiers: PriceTiers) {
        lock(&self.0).price = Some(tiers);
    }

    /// A person pays at an open session's link: it completes and makes its subscription, active.
    pub fn pay(&self, session: &str) {
        let mut held = lock(&self.0);
        let Some((asked, open)) = held.sessions.get(session).cloned() else { return };
        if open.state != CheckoutState::Open {
            return;
        }
        let customer = asked.customer.clone().unwrap_or_else(|| held.id("cus"));
        held.customers.insert(customer.clone());
        let id = held.id("sub");
        let item = held.id("si");
        let subscription = Subscription {
            id: id.clone(),
            customer: customer.clone(),
            status: "active".to_owned(),
            item: Some(item),
            quantity: asked.quantity,
            period_end: None,
            ends_at_period_end: false,
            team: Some(asked.team.clone()),
            discounts: asked
                .promo_code
                .as_deref()
                .and_then(|code| {
                    promos().into_iter().find(|(c, _)| c.eq_ignore_ascii_case(code.trim())).map(|(_, d)| d)
                })
                .map(|d| vec![d])
                .unwrap_or_default(),
        };
        held.collect_first_month(&subscription);
        held.subscriptions.insert(id.clone(), subscription);
        let done = CheckoutSession {
            url: None,
            state: CheckoutState::Complete,
            subscription: Some(id),
            customer: Some(customer),
            ..open
        };
        held.sessions.insert(session.to_owned(), (asked, done));
    }

    /// The subscription has `discounts` from now on, as a coupon applied or removed at Stripe.
    pub fn set_discounts(&self, subscription: &str, discounts: Vec<weft_domain::Discount>) {
        if let Some(found) = lock(&self.0).subscriptions.get_mut(subscription) {
            found.discounts = discounts;
        }
    }

    /// Stripe moves a subscription to `status`.
    pub fn set_status(&self, subscription: &str, status: &str) {
        if let Some(found) = lock(&self.0).subscriptions.get_mut(subscription) {
            status.clone_into(&mut found.status);
        }
    }

    /// Stripe knows no such subscription or checkout session from now on, as with the key of another account.
    pub fn forget(&self, id: &str) {
        let mut held = lock(&self.0);
        held.subscriptions.remove(id);
        held.sessions.remove(id);
    }

    /// The operator deletes a customer in Stripe's dashboard, which ends its subscriptions.
    pub fn delete_customer(&self, customer: &str) {
        let mut held = lock(&self.0);
        held.customers.remove(customer);
        for theirs in held.subscriptions.values_mut().filter(|s| s.customer == customer) {
            "canceled".clone_into(&mut theirs.status);
        }
    }

    /// A subscription's period ends at `end` from now on.
    pub fn set_period_end(&self, subscription: &str, end: weft_domain::Timestamp) {
        if let Some(found) = lock(&self.0).subscriptions.get_mut(subscription) {
            found.period_end = Some(end);
        }
    }

    /// Making a customer waits once before it answers from now on, as a call to Stripe does.
    pub fn takes_its_time(&self) {
        lock(&self.0).slow = true;
    }

    /// A session's link runs out unpaid.
    pub fn expire(&self, session: &str) {
        if let Some((_, open)) = lock(&self.0).sessions.get_mut(session)
            && open.state == CheckoutState::Open
        {
            open.state = CheckoutState::Expired;
            open.url = None;
        }
    }

    /// The checkout sessions made for `team`, oldest first.
    pub fn sessions_for(&self, team: &TeamId) -> Vec<CheckoutSession> {
        lock(&self.0)
            .sessions
            .values()
            .filter(|(asked, _)| asked.team == *team)
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// What Weft asked for when it made checkout session `id`.
    pub fn asked_for(&self, id: &str) -> Option<NewCheckout> {
        lock(&self.0).sessions.get(id).map(|(asked, _)| asked.clone())
    }

    /// The subscriptions made for `team`, oldest first.
    pub fn subscriptions_for(&self, team: &TeamId) -> Vec<Subscription> {
        lock(&self.0).subscriptions.values().filter(|s| s.team.as_ref() == Some(team)).cloned().collect()
    }

    fn found(&self, subscription: &str) -> Result<Subscription, BillingError> {
        lock(&self.0)
            .subscriptions
            .get(subscription)
            .cloned()
            .ok_or_else(|| BillingError::NotFound(format!("subscription {subscription}")))
    }
}

impl BillingProvider for FakeStripe {
    async fn price(&self, id: &str) -> Result<PriceTiers, BillingError> {
        if id != PLAN_PRICE {
            return Err(BillingError::NotFound(format!("price {id}")));
        }
        Ok(lock(&self.0).price.clone().unwrap_or_else(PriceTiers::plan))
    }

    async fn takes_code(&self, code: &str) -> Result<(), BillingError> {
        if code.trim().eq_ignore_ascii_case("INVALID") {
            return Err(BillingError::Refused("Promotion code not found or inactive".to_owned()));
        }
        Ok(())
    }

    async fn start_checkout(&self, checkout: &NewCheckout) -> Result<CheckoutSession, BillingError> {
        if checkout.price != PLAN_PRICE {
            return Err(BillingError::Refused(format!("No such price: '{}'", checkout.price)));
        }
        if let Some(code) = &checkout.promo_code {
            self.takes_code(code).await?;
        }
        let mut held = lock(&self.0);
        if let Some(customer) = &checkout.customer {
            held.has_customer(customer)?;
        }
        let id = held.id("cs");
        let session = CheckoutSession {
            url: Some(format!("https://checkout.stripe.test/c/pay/{id}")),
            id: id.clone(),
            state: CheckoutState::Open,
            team: Some(checkout.team.clone()),
            subscription: None,
            customer: checkout.customer.clone(),
        };
        held.sessions.insert(id, (checkout.clone(), session.clone()));
        Ok(session)
    }

    async fn checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        lock(&self.0)
            .sessions
            .get(id)
            .map(|(_, session)| session.clone())
            .ok_or_else(|| BillingError::NotFound(format!("checkout session {id}")))
    }

    async fn expire_checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        self.expire(id);
        BillingProvider::checkout(self, id).await
    }

    async fn subscription(&self, id: &str) -> Result<Subscription, BillingError> {
        self.found(id)
    }

    async fn set_quantity(
        &self,
        subscription: &str,
        item: &str,
        quantity: u64,
    ) -> Result<Subscription, BillingError> {
        let mut held = lock(&self.0);
        let found = held
            .subscriptions
            .get_mut(subscription)
            .ok_or_else(|| BillingError::NotFound(format!("subscription {subscription}")))?;
        if found.status == "canceled" {
            return Err(BillingError::Refused(
                "A canceled subscription can only update its metadata".to_owned(),
            ));
        }
        if found.item.as_deref() != Some(item) {
            return Err(BillingError::Refused(format!("No such subscription item: '{item}'")));
        }
        found.quantity = quantity;
        Ok(found.clone())
    }

    async fn cancel(&self, subscription: &str) -> Result<Subscription, BillingError> {
        self.set_status(subscription, "canceled");
        self.found(subscription)
    }

    async fn portal(&self, customer: &str, _return_url: &str) -> Result<String, BillingError> {
        let mut held = lock(&self.0);
        held.has_customer(customer)?;
        Ok(format!("https://billing.stripe.test/p/session/{}", held.id("bps")))
    }

    async fn make_customer(&self, team: &TeamId, gone: Option<&str>) -> Result<String, BillingError> {
        let mut waits = lock(&self.0).slow;
        poll_fn(|cx| {
            if std::mem::take(&mut waits) {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            Poll::Ready(())
        })
        .await;
        let mut held = lock(&self.0);
        let asked = (team.clone(), gone.map(str::to_owned));
        if let Some(made) = held.made_for.get(&asked) {
            return Ok(made.clone());
        }
        let id = held.id("cus");
        held.customers.insert(id.clone());
        held.made_for.insert(asked, id.clone());
        Ok(id)
    }

    async fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        idempotency_key: &str,
        description: &str,
    ) -> Result<String, BillingError> {
        let mut held = lock(&self.0);
        held.has_customer(customer)?;
        let asked = Credited { customer: customer.to_owned(), cents };
        if let Some((credited, id)) = held.balance_credits.get(idempotency_key) {
            if *credited != asked {
                return Err(BillingError::Refused(
                    "Keys for idempotent requests can only be used with the same parameters they were first used with."
                        .to_owned(),
                ));
            }
            return Ok(id.clone());
        }
        let id = held.id("cbt");
        let made = BalanceCredit { id: id.clone(), cents, description: Some(description.to_owned()) };
        held.credits.push((asked.clone(), made));
        held.balance_credits.insert(idempotency_key.to_owned(), (asked, id.clone()));
        Ok(id)
    }

    async fn credits(&self, customer: &str) -> Result<Vec<BalanceCredit>, BillingError> {
        let held = lock(&self.0);
        held.has_customer(customer)?;
        let theirs = held.credits.iter().rev().filter(|(credited, _)| credited.customer == customer);
        Ok(theirs.map(|(_, made)| made.clone()).collect())
    }

    async fn paid_invoices(&self, customer: &str) -> Result<Vec<CollectedInvoice>, BillingError> {
        let held = lock(&self.0);
        held.has_customer(customer)?;
        Ok(held.paid_by(customer))
    }
}

impl FakeStripe {
    /// Every idempotency key is forgotten, as Stripe may after 24 hours: the same call then makes another.
    pub fn forget_keys(&self) {
        let mut held = lock(&self.0);
        held.balance_credits.clear();
        held.made_for.clear();
    }

    /// Balance transaction ids credited under each idempotency key, for tests.
    pub fn balance_credits(&self) -> BTreeMap<String, String> {
        lock(&self.0).balance_credits.iter().map(|(key, (_, id))| (key.clone(), id.clone())).collect()
    }

    /// Every credit made, whose and how much.
    pub fn credited(&self) -> Vec<Credited> {
        lock(&self.0).credits.iter().map(|(credited, _)| credited.clone()).collect()
    }
}

#[cfg(test)]
#[path = "billing_tests.rs"]
mod tests;
