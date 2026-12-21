//! Stripe in memory (`FakeStripe`), which a test pays at and moves as Stripe would, and each team's billing kept in
//! memory with its billing lock (`MemoryBilling`), decision 0087.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::Mutex;
use std::task::{Poll, Waker};

use weft_domain::{PriceTiers, TeamBilling, TeamId};
use weft_ports::{
    BillingError, BillingProvider, BillingStore, BillingStoreError, CheckoutSession, CheckoutState,
    NewCheckout, Subscription,
};

use crate::lock;

/// The id of the plan's price in a `FakeStripe`.
pub const PLAN_PRICE: &str = "price_plan";

/// Promotion codes a checkout can carry, and the discount each puts on the subscription it makes, as the Stripe
/// stand-in for browser tests has them.
fn promos() -> [(&'static str, weft_domain::Discount); 2] {
    let coupon = |name: &str, duration: &str| weft_domain::Discount {
        name: Some(name.to_owned()),
        percent_off: Some(10_000),
        amount_off: None,
        currency: None,
        duration: duration.to_owned(),
        duration_in_months: None,
        ends_at: None,
    };
    [("ADMINREMIX", coupon("AdminRemix 100% off", "forever")), ("FIRSTMONTH", coupon("First month", "once"))]
}

#[derive(Debug, Default)]
struct Held {
    price: Option<PriceTiers>,
    sessions: BTreeMap<String, (NewCheckout, CheckoutSession)>,
    subscriptions: BTreeMap<String, Subscription>,
    customers: BTreeSet<String>,
    /// Idempotency key → balance transaction id (decision 0197).
    balance_credits: BTreeMap<String, String>,
    next: u64,
}

impl Held {
    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}_test_{}", self.next)
    }
}

/// Stripe as a test sets it up: the plan's price under `PLAN_PRICE`, checkout sessions paid with `pay`,
/// subscriptions moved with `set_status`.
#[derive(Debug, Default)]
pub struct FakeStripe(Mutex<Held>);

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

    async fn start_checkout(&self, checkout: &NewCheckout) -> Result<CheckoutSession, BillingError> {
        if checkout.price != PLAN_PRICE {
            return Err(BillingError::Refused(format!("No such price: '{}'", checkout.price)));
        }
        if checkout.promo_code.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("INVALID")) {
            return Err(BillingError::Refused("Promotion code not found or inactive".to_owned()));
        }
        let mut held = lock(&self.0);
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
        if !held.customers.contains(customer) {
            return Err(BillingError::NotFound(format!("customer {customer}")));
        }
        Ok(format!("https://billing.stripe.test/p/session/{}", held.id("bps")))
    }

    async fn ensure_customer(&self, _team: &TeamId, customer: Option<&str>) -> Result<String, BillingError> {
        if let Some(id) = customer.filter(|c| !c.is_empty()) {
            lock(&self.0).customers.insert(id.to_owned());
            return Ok(id.to_owned());
        }
        let mut held = lock(&self.0);
        let id = held.id("cus");
        held.customers.insert(id.clone());
        Ok(id)
    }

    async fn credit_balance(
        &self,
        customer: &str,
        _cents: u64,
        idempotency_key: &str,
        _description: &str,
    ) -> Result<String, BillingError> {
        let mut held = lock(&self.0);
        if !held.customers.contains(customer) {
            return Err(BillingError::NotFound(format!("customer {customer}")));
        }
        if let Some(existing) = held.balance_credits.get(idempotency_key) {
            return Ok(existing.clone());
        }
        let id = held.id("cbt");
        held.balance_credits.insert(idempotency_key.to_owned(), id.clone());
        Ok(id)
    }
}

impl FakeStripe {
    /// Balance transaction ids credited under each idempotency key, for tests.
    pub fn balance_credits(&self) -> BTreeMap<String, String> {
        lock(&self.0).balance_credits.clone()
    }
}

/// Each team's billing, by team, and the teams whose billing lock is held, with the tasks waiting for one.
#[derive(Debug, Default)]
pub struct MemoryBilling {
    billings: Mutex<BTreeMap<TeamId, TeamBilling>>,
    held: Mutex<(BTreeSet<TeamId>, Vec<Waker>)>,
}

/// A team's billing lock while it is held.
#[derive(Debug)]
pub struct HeldBilling(TeamId);

impl BillingStore for MemoryBilling {
    type BillingLock = HeldBilling;

    async fn billing(&self, team: &TeamId) -> Result<Option<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).get(team).cloned())
    }

    async fn billings(&self) -> Result<Vec<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).values().filter(|b| b.subscription.is_some()).cloned().collect())
    }

    async fn billing_for_customer(&self, customer: &str) -> Result<Option<TeamBilling>, BillingStoreError> {
        Ok(lock(&self.billings).values().find(|b| b.customer.as_deref() == Some(customer)).cloned())
    }

    async fn save_billing(&self, billing: &TeamBilling) -> Result<(), BillingStoreError> {
        lock(&self.billings).insert(billing.team.clone(), billing.clone());
        Ok(())
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<HeldBilling, BillingStoreError> {
        poll_fn(|cx| {
            let mut held = lock(&self.held);
            if held.0.insert(team.clone()) {
                Poll::Ready(())
            } else {
                held.1.push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
        Ok(HeldBilling(team.clone()))
    }

    async fn unlock_billing(&self, held: HeldBilling) {
        let waiting = {
            let mut locks = lock(&self.held);
            locks.0.remove(&held.0);
            std::mem::take(&mut locks.1)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use weft_testkit::billing_provider::StripeHost;

    use super::*;

    impl StripeHost for FakeStripe {
        fn plan_price(&self) -> String {
            PLAN_PRICE.to_owned()
        }
        fn pay(&self, session: &str) {
            FakeStripe::pay(self, session);
        }
        fn set_status(&self, subscription: &str, status: &str) {
            FakeStripe::set_status(self, subscription, status);
        }
        fn expire(&self, session: &str) {
            FakeStripe::expire(self, session);
        }
    }

    weft_testkit::billing_provider_contract!((FakeStripe::default(), ()));
    weft_testkit::billing_store_contract!((MemoryBilling::default(), ()));

    #[test]
    fn a_second_holder_of_a_teams_billing_lock_waits_for_the_first() {
        let store = MemoryBilling::default();
        let team = TeamId::parse("team_a").unwrap();
        let first = weft_testkit::block_on(store.lock_billing(&team)).unwrap();
        let mut second = Box::pin(store.lock_billing(&team));
        let mut cx = std::task::Context::from_waker(Waker::noop());
        assert!(second.as_mut().poll(&mut cx).is_pending(), "held by the first");
        let other = weft_testkit::block_on(store.lock_billing(&TeamId::parse("team_b").unwrap())).unwrap();
        assert!(second.as_mut().poll(&mut cx).is_pending(), "another team's lock is its own");
        weft_testkit::block_on(store.unlock_billing(first));
        assert!(matches!(second.as_mut().poll(&mut cx), Poll::Ready(Ok(_))), "given back");
        weft_testkit::block_on(store.unlock_billing(other));
    }

    #[test]
    fn a_session_is_paid_once_at_most() {
        let stripe = FakeStripe::default();
        let team = TeamId::parse("team_a").unwrap();
        let asked = NewCheckout {
            team: team.clone(),
            price: PLAN_PRICE.to_owned(),
            quantity: 1,
            customer: None,
            promo_code: None,
            success_url: "https://weft.test/team".to_owned(),
            cancel_url: "https://weft.test/team".to_owned(),
        };
        let session = weft_testkit::block_on(stripe.start_checkout(&asked)).unwrap();
        stripe.pay(&session.id);
        stripe.pay(&session.id);
        assert_eq!(stripe.subscriptions_for(&team).len(), 1);
        assert_eq!(stripe.sessions_for(&team).len(), 1);
    }
}
