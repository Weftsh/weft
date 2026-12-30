//! The `BillingProvider` and `BillingEvents` contracts against Stripe in test mode, on demand (`.github/workflows/vendors.yml`, decision
//! 0125), answering for what the stand-in in `tests.rs` answers for here.
//!
//! ```sh
//! WEFT_STRIPE_TEST_KEY=sk_test_... cargo nextest run -p weft-adapter-stripe --features stripe --test-threads 1 \
//!   account_tests
//! ```
//!
//! The key is a test mode secret key, `sk_test_` (a live one is refused before anything is sent), of an account
//! whose customer portal settings were saved once in test mode, as Stripe asks before it opens a portal. Each case
//! makes the plan's price under a product of its own, `Weft contract <random>`, and its guard takes away what the case
//! made, however it ended: every customer who bought at that price is deleted, which ends their subscriptions, and the
//! price and the product are archived, as Stripe keeps a product that has had a price; what it could not, it names in
//! the log. A person pays at a checkout's page with Stripe's test card that always succeeds, in a headless Chrome
//! (`tools/stripe-pay.mjs`: Node, and Playwright as `WEFT_PLAYWRIGHT` or `playwright` names it, with `CHROME_PATH`); a
//! subscription goes `past_due` as Stripe moves one whose card is declined: its card swapped for Stripe's test card
//! that attaches but fails when charged, and the subscription billed at once. The webhook endpoints a case makes, at
//! `example.com`, are deleted when it ends.

use std::collections::BTreeSet;
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use weft_domain::{PriceTiers, TeamId};
use weft_ports::{
    BalanceCredit, BillingEndpoint, BillingError, BillingEvents, BillingEventsError, BillingProvider,
    CheckoutSession, CollectedInvoice, NewCheckout, Subscription,
};
use weft_reach::Trust;
use weft_testkit::billing_events::EndpointsHost;
use weft_testkit::billing_provider::StripeHost;
use weft_testkit::real::{random_hex, setting};
use weft_testkit::time_that_ran::Limit;

use super::api::{Api, Call};
use super::{API, Stripe};

const PAY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tools/stripe-pay.mjs");

fn key() -> String {
    let key = setting("WEFT_STRIPE_TEST_KEY");
    assert!(key.starts_with("sk_test_"), "WEFT_STRIPE_TEST_KEY must be a test mode secret key (sk_test_...)");
    key
}

fn object(api: &Api, call: Call<'_>, path: &str) -> Value {
    api.call(call, path, path).unwrap_or_else(|e| panic!("Stripe refused {path}: {e}"))
}

fn text(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_else(|| panic!("no {field} in {value}")).to_owned()
}

/// `check` until it answers, every half second for `seconds`, or the case fails saying `what` it waited for.
fn until<T>(what: &str, seconds: u64, check: impl Fn() -> Option<T>) -> T {
    let limit = Limit::of(Duration::from_secs(seconds));
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(!limit.is_over(), "{what}, not within {seconds} s");
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// What a case made at Stripe, taken away when it ends.
struct Made {
    api: Api,
    product: String,
    price: String,
}

impl Drop for Made {
    fn drop(&mut self) {
        let mut left = Vec::new();
        let query = [("price", self.price.as_str()), ("status", "all"), ("limit", "100")];
        match self.api.call(Call::Get(&query), "/v1/subscriptions", "subscriptions") {
            Ok(listed) => {
                let mut customers: Vec<&str> = listed["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s["customer"].as_str())
                    .collect();
                customers.sort_unstable();
                customers.dedup();
                for customer in customers {
                    let path = format!("/v1/customers/{customer}");
                    if let Err(e) = self.api.call(Call::Delete, &path, customer) {
                        left.push(format!("{customer}: {e}"));
                    }
                }
            }
            Err(e) => left.push(format!("the subscriptions at {}: {e}", self.price)),
        }
        for path in [format!("/v1/prices/{}", self.price), format!("/v1/products/{}", self.product)] {
            if let Err(e) = self.api.call(Call::Post(&[("active", "false")]), &path, &path) {
                left.push(format!("{path}: {e}"));
            }
        }
        if !left.is_empty() {
            eprintln!("left at Stripe, to take away by hand: {}", left.join("; "));
        }
    }
}

/// The adapter on the test mode account, which a case pays at and moves as Stripe would.
struct Account {
    stripe: Stripe,
    api: Api,
    price: String,
}

async fn account() -> (Account, Made) {
    let key = key();
    let api = Api::at(API, &key, "", &Trust::default());
    let name = format!("Weft contract {}", random_hex(6));
    let product = text(&object(&api, Call::Post(&[("name", &name)]), "/v1/products"), "id");
    let tiers = [
        ("product", product.as_str()),
        ("currency", "usd"),
        ("recurring[interval]", "month"),
        ("billing_scheme", "tiered"),
        ("tiers_mode", "graduated"),
        ("tiers[0][up_to]", "2"),
        ("tiers[0][flat_amount]", "500"),
        ("tiers[0][unit_amount]", "0"),
        ("tiers[1][up_to]", "inf"),
        ("tiers[1][unit_amount]", "300"),
    ];
    let price = text(&object(&api, Call::Post(&tiers), "/v1/prices"), "id");
    let made = Made { api: Api::at(API, &key, "", &Trust::default()), product, price: price.clone() };
    (Account { stripe: Stripe::new(&key, &price, &Trust::default()), api, price }, made)
}

impl BillingProvider for Account {
    async fn price(&self, id: &str) -> Result<PriceTiers, BillingError> {
        self.stripe.price(id).await
    }
    async fn takes_code(&self, code: &str) -> Result<(), BillingError> {
        self.stripe.takes_code(code).await
    }
    async fn start_checkout(&self, c: &NewCheckout) -> Result<CheckoutSession, BillingError> {
        self.stripe.start_checkout(c).await
    }
    async fn checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        self.stripe.checkout(id).await
    }
    async fn expire_checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        self.stripe.expire_checkout(id).await
    }
    async fn subscription(&self, id: &str) -> Result<Subscription, BillingError> {
        self.stripe.subscription(id).await
    }
    async fn set_quantity(&self, s: &str, i: &str, q: u64) -> Result<Subscription, BillingError> {
        self.stripe.set_quantity(s, i, q).await
    }
    async fn cancel(&self, s: &str) -> Result<Subscription, BillingError> {
        self.stripe.cancel(s).await
    }
    async fn portal(&self, c: &str, r: &str) -> Result<String, BillingError> {
        self.stripe.portal(c, r).await
    }
    async fn make_customer(&self, team: &TeamId, gone: Option<&str>) -> Result<String, BillingError> {
        self.stripe.make_customer(team, gone).await
    }
    async fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        key: &str,
        description: &str,
    ) -> Result<String, BillingError> {
        self.stripe.credit_balance(customer, cents, key, description).await
    }
    async fn credits(&self, customer: &str) -> Result<Vec<BalanceCredit>, BillingError> {
        self.stripe.credits(customer).await
    }
    async fn paid_invoices(&self, customer: &str) -> Result<Vec<CollectedInvoice>, BillingError> {
        self.stripe.paid_invoices(customer).await
    }
}

impl StripeHost for Account {
    fn plan_price(&self) -> String {
        self.price.clone()
    }

    fn pay(&self, session: &str) {
        let path = format!("/v1/checkout/sessions/{session}");
        let link = text(&object(&self.api, Call::Get(&[]), &path), "url");
        let paid =
            Command::new("node").arg(PAY).arg(&link).output().expect("node, to pay at the checkout's page");
        let said =
            format!("{}{}", String::from_utf8_lossy(&paid.stdout), String::from_utf8_lossy(&paid.stderr));
        assert!(paid.status.success(), "paying at {session}'s page failed:\n{said}");
        until(&format!("{session} complete once paid ({said})"), 60, || {
            let read = object(&self.api, Call::Get(&[]), &path);
            (read["status"] == "complete").then_some(())
        });
    }

    fn set_status(&self, subscription: &str, status: &str) {
        assert_eq!(status, "past_due", "test mode moves a subscription only as its card does: past_due");
        let path = format!("/v1/subscriptions/{subscription}");
        let customer = text(&object(&self.api, Call::Get(&[]), &path), "customer");
        let declines = "/v1/payment_methods/pm_card_chargeCustomerFail/attach";
        let card = text(&object(&self.api, Call::Post(&[("customer", &customer)]), declines), "id");
        let billed = [
            ("default_payment_method", card.as_str()),
            ("billing_cycle_anchor", "now"),
            ("proration_behavior", "none"),
            ("payment_behavior", "allow_incomplete"),
        ];
        // Stripe may answer the declined charge itself: the subscription's status is what counts.
        let answered = self.api.call(Call::Post(&billed), &path, subscription);
        until(
            &format!("{subscription} past_due once billed with a declining card ({answered:?})"),
            60,
            || (object(&self.api, Call::Get(&[]), &path)["status"] == "past_due").then_some(()),
        );
    }

    fn delete_customer(&self, customer: &str) {
        object(&self.api, Call::Delete, &format!("/v1/customers/{customer}"));
    }

    fn expire(&self, session: &str) {
        object(&self.api, Call::Post(&[]), &format!("/v1/checkout/sessions/{session}/expire"));
    }
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::billing_provider_contract!(async account(), run);

/// The webhook endpoints a case made at Stripe, deleted when it ends.
struct MadeEndpoints {
    api: Api,
    ids: Arc<Mutex<Vec<String>>>,
}

impl Drop for MadeEndpoints {
    fn drop(&mut self) {
        for id in self.ids.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            if let Err(e) = self.api.call(Call::Delete, &format!("/v1/webhook_endpoints/{id}"), id) {
                eprintln!("left at Stripe, to take away by hand: the webhook endpoint {id}: {e}");
            }
        }
    }
}

/// The adapter on the test mode account, where a case makes webhook endpoints of its own.
struct Endpoints {
    stripe: Stripe,
    api: Api,
    ids: Arc<Mutex<Vec<String>>>,
}

async fn endpoints() -> (Endpoints, MadeEndpoints) {
    let key = key();
    let ids = Arc::default();
    let made = MadeEndpoints { api: Api::at(API, &key, "", &Trust::default()), ids: Arc::clone(&ids) };
    (
        Endpoints {
            stripe: Stripe::new(&key, "", &Trust::default()),
            api: Api::at(API, &key, "", &Trust::default()),
            ids,
        },
        made,
    )
}

impl BillingEvents for Endpoints {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        self.stripe.endpoints().await
    }
    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        self.stripe.set_events(id, events).await
    }
}

impl EndpointsHost for Endpoints {
    /// Stripe makes every endpoint enabled: one that is not is disabled after.
    fn make_endpoint(&self, url: &str, enabled: bool, events: &BTreeSet<String>) -> String {
        let mut form = vec![("url", url)];
        form.extend(events.iter().map(|event| ("enabled_events[]", event.as_str())));
        let id = text(&object(&self.api, Call::Post(&form), "/v1/webhook_endpoints"), "id");
        self.ids.lock().unwrap().push(id.clone());
        if !enabled {
            let path = format!("/v1/webhook_endpoints/{id}");
            object(&self.api, Call::Post(&[("disabled", "true")]), &path);
        }
        id
    }
}

weft_testkit::billing_events_contract!(async endpoints(), run);
