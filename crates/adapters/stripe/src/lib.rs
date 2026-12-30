//! `BillingProvider` over Stripe's REST API (decision 0087): form-encoded requests with the operator's secret key
//! and a pinned API version, no SDK. The key is never shown: not in `Debug`, not in an error.

mod api;
mod events;
mod read;

use std::sync::Arc;

use weft_domain::{PriceTiers, TeamId};
use weft_ports::{
    BalanceCredit, BillingError, BillingProvider, CheckoutSession, CheckoutState, CollectedInvoice,
    NewCheckout, Subscription,
};
use weft_reach::Trust;

use api::{Api, Call, blocking, every};
use read::TEAM_KEY;

/// Read each discount's coupon with the subscription: unexpanded, `discounts` is only ids.
const EXPAND_DISCOUNTS: [(&str, &str); 2] = [("expand[]", "discounts"), ("expand[]", "items.data.discounts")];

/// Stripe's own API.
pub const API: &str = "https://api.stripe.com";

#[derive(Debug, Clone)]
pub struct Stripe {
    api: Arc<Api>,
}

impl Stripe {
    /// Stripe, called with the operator's secret key; `plan_price` is the price its teams' plans are at.
    pub fn new(key: &str, plan_price: &str, trust: &Trust) -> Self {
        Self::at(API, key, plan_price, trust)
    }

    /// The same, at the API at `base` (a stand-in, in tests and hand runs).
    pub fn at(base: &str, key: &str, plan_price: &str, trust: &Trust) -> Self {
        Self { api: Arc::new(Api::at(base, key, plan_price, trust)) }
    }

    async fn call<T: Send + 'static, E: From<BillingError> + Send + 'static>(
        &self,
        call: impl FnOnce(&Api) -> Result<T, E> + Send + 'static,
    ) -> Result<T, E> {
        let api = Arc::clone(&self.api);
        blocking(move || call(&api)).await
    }
}

/// A path segment of an id Stripe gave, which never needs escaping; anything else is refused before it is sent.
fn segment(id: &str) -> Result<&str, BillingError> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Ok(id)
    } else {
        Err(BillingError::NotFound(format!("{id:?}")))
    }
}

/// Why a call whose path names `customer`, and nothing else, was not done: what is not found is the customer.
fn of_customer(customer: &str, error: BillingError) -> BillingError {
    match error {
        BillingError::NotFound(_) => BillingError::NoCustomer(format!("No such customer: '{customer}'")),
        error => error,
    }
}

/// The active promotion code a person knows as `code`.
fn promotion(api: &Api, code: &str) -> Result<read::PromotionCode, BillingError> {
    let query = [("code", code), ("active", "true"), ("limit", "1"), ("expand[]", "data.coupon")];
    read::promotion_code(&api.call(Call::Get(&query), "/v1/promotion_codes", "promotion code")?)
}

impl BillingProvider for Stripe {
    async fn price(&self, id: &str) -> Result<PriceTiers, BillingError> {
        let path = format!("/v1/prices/{}", segment(id)?);
        let what = format!("price {id}");
        self.call(move |api| read::price(&api.call(Call::Get(&[("expand[]", "tiers")]), &path, &what)?)).await
    }

    async fn takes_code(&self, code: &str) -> Result<(), BillingError> {
        let code = code.trim().to_owned();
        self.call(move |api| promotion(api, &code).map(|_| ())).await
    }

    async fn start_checkout(&self, checkout: &NewCheckout) -> Result<CheckoutSession, BillingError> {
        let checkout = checkout.clone();
        self.call(move |api| {
            let promo = checkout
                .promo_code
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|code| promotion(api, code))
                .transpose()?;
            let team = checkout.team.as_str();
            let quantity = checkout.quantity.to_string();
            let metadata = format!("subscription_data[metadata][{TEAM_KEY}]");
            let mut form = vec![
                ("mode", "subscription"),
                ("line_items[0][price]", checkout.price.as_str()),
                ("line_items[0][quantity]", quantity.as_str()),
                ("client_reference_id", team),
                (metadata.as_str(), team),
                ("success_url", checkout.success_url.as_str()),
                ("cancel_url", checkout.cancel_url.as_str()),
            ];
            // Only skip collecting a card when a promotion code is genuinely $0 forever (100% off, duration=forever).
            // Stripe rejects passing both discounts and allow_promotion_codes on the same session.
            if let Some(promo) = &promo {
                form.push(("discounts[0][promotion_code]", promo.id.as_str()));
                form.push((
                    "payment_method_collection",
                    if promo.free_forever { "if_required" } else { "always" },
                ));
            } else {
                form.push(("allow_promotion_codes", "true"));
                form.push(("payment_method_collection", "always"));
            }
            if let Some(customer) = &checkout.customer {
                form.push(("customer", customer.as_str()));
            }
            read::checkout(&api.call(Call::Post(&form), "/v1/checkout/sessions", "such price")?)
        })
        .await
    }

    async fn checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        let path = format!("/v1/checkout/sessions/{}", segment(id)?);
        let what = format!("checkout session {id}");
        self.call(move |api| read::checkout(&api.call(Call::Get(&[]), &path, &what)?)).await
    }

    /// Stripe refuses to end a session that is over: that refusal is answered with what became of it instead.
    async fn expire_checkout(&self, id: &str) -> Result<CheckoutSession, BillingError> {
        let path = format!("/v1/checkout/sessions/{}", segment(id)?);
        let what = format!("checkout session {id}");
        self.call(move |api| match api.call(Call::Post(&[]), &format!("{path}/expire"), &what) {
            Ok(ended) => read::checkout(&ended),
            Err(BillingError::Refused(why)) => {
                let now = read::checkout(&api.call(Call::Get(&[]), &path, &what)?)?;
                if now.state == CheckoutState::Open { Err(BillingError::Refused(why)) } else { Ok(now) }
            }
            Err(error) => Err(error),
        })
        .await
    }

    async fn subscription(&self, id: &str) -> Result<Subscription, BillingError> {
        let path = format!("/v1/subscriptions/{}", segment(id)?);
        let what = format!("subscription {id}");
        self.call(move |api| {
            read::subscription(&api.call(Call::Get(&EXPAND_DISCOUNTS), &path, &what)?, &api.plan_price)
        })
        .await
    }

    async fn set_quantity(
        &self,
        subscription: &str,
        item: &str,
        quantity: u64,
    ) -> Result<Subscription, BillingError> {
        let path = format!("/v1/subscriptions/{}", segment(subscription)?);
        let what = format!("subscription {subscription}");
        let item = segment(item)?.to_owned();
        self.call(move |api| {
            let quantity = quantity.to_string();
            let form = [
                ("items[0][id]", item.as_str()),
                ("items[0][quantity]", quantity.as_str()),
                ("proration_behavior", "create_prorations"),
                EXPAND_DISCOUNTS[0],
                EXPAND_DISCOUNTS[1],
            ];
            read::subscription(&api.call(Call::Post(&form), &path, &what)?, &api.plan_price)
        })
        .await
    }

    async fn cancel(&self, subscription: &str) -> Result<Subscription, BillingError> {
        let path = format!(
            "/v1/subscriptions/{}?expand[]=discounts&expand[]=items.data.discounts",
            segment(subscription)?
        );
        let what = format!("subscription {subscription}");
        self.call(move |api| read::subscription(&api.call(Call::Delete, &path, &what)?, &api.plan_price))
            .await
    }

    async fn portal(&self, customer: &str, return_url: &str) -> Result<String, BillingError> {
        let customer = segment(customer)?.to_owned();
        let return_url = return_url.to_owned();
        self.call(move |api| {
            let form = [("customer", customer.as_str()), ("return_url", return_url.as_str())];
            let what = format!("customer {customer}");
            let session = api.call(Call::Post(&form), "/v1/billing_portal/sessions", &what)?;
            session
                .get("url")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| BillingError::Refused("Stripe gave no portal link".to_owned()))
        })
        .await
    }

    async fn make_customer(&self, team: &TeamId, gone: Option<&str>) -> Result<String, BillingError> {
        let team = team.as_str().to_owned();
        // One customer for a team, however often it is asked for one: a credit on another would never be spent. Stripe
        // answers a key with what it first made for a day, deleted since or not, so the next one has a key of its own.
        let key = match gone {
            None => format!("weft-customer-{team}"),
            Some(gone) => format!("weft-customer-{team}-after-{}", segment(gone)?),
        };
        self.call(move |api| {
            let metadata = format!("metadata[{TEAM_KEY}]");
            let form = [(metadata.as_str(), team.as_str())];
            let made =
                api.call(Call::PostIdempotent { form: &form, key: &key }, "/v1/customers", "customer")?;
            made.get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| BillingError::Refused("Stripe gave no customer id".to_owned()))
        })
        .await
    }

    async fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        idempotency_key: &str,
        description: &str,
    ) -> Result<String, BillingError> {
        let customer = segment(customer)?.to_owned();
        let amount = (-(i64::try_from(cents).unwrap_or(i64::MAX))).to_string();
        let idempotency_key = idempotency_key.to_owned();
        let description = description.to_owned();
        self.call(move |api| {
            let path = format!("/v1/customers/{customer}/balance_transactions");
            let form =
                [("amount", amount.as_str()), ("currency", "usd"), ("description", description.as_str())];
            let made = api
                .call(Call::PostIdempotent { form: &form, key: &idempotency_key }, &path, "customer")
                .map_err(|error| of_customer(&customer, error))?;
            made.get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| BillingError::Refused("Stripe gave no balance transaction id".to_owned()))
        })
        .await
    }

    async fn credits(&self, customer: &str) -> Result<Vec<BalanceCredit>, BillingError> {
        const WHAT: &str = "balance transactions";
        let customer = segment(customer)?.to_owned();
        self.call(move |api| {
            let path = format!("/v1/customers/{customer}/balance_transactions");
            let all = every(
                WHAT,
                |transaction: &read::Transaction| &transaction.id,
                |query| read::page(&api.call(Call::Get(query), &path, "customer")?, WHAT, read::transaction),
            )
            .map_err(|error| of_customer(&customer, error))?;
            Ok(all
                .into_iter()
                .filter(|transaction| transaction.amount < 0)
                .map(|read::Transaction { id, amount, description }| BalanceCredit {
                    id,
                    cents: amount.unsigned_abs(),
                    description,
                })
                .collect())
        })
        .await
    }

    /// Stripe lists them by when they were made, newest first.
    async fn paid_invoices(&self, customer: &str) -> Result<Vec<CollectedInvoice>, BillingError> {
        const WHAT: &str = "invoices";
        // Never sent empty: a list for no customer is everybody's.
        let customer = segment(customer)?.to_owned();
        self.call(move |api| {
            let mut all = every(
                WHAT,
                |invoice: &CollectedInvoice| &invoice.id,
                |query| {
                    let query = [&[("customer", customer.as_str()), ("status", "paid")], query].concat();
                    read::page(&api.call(Call::Get(&query), "/v1/invoices", WHAT)?, WHAT, read::paid_invoice)
                },
            )?;
            all.reverse();
            all.sort_by_key(|invoice| invoice.paid_at);
            Ok(all)
        })
        .await
    }
}

#[cfg(test)]
#[cfg(feature = "stripe")]
#[path = "account_tests.rs"]
mod account_tests;
#[cfg(test)]
#[path = "adapter_tests.rs"]
mod adapter_tests;
#[cfg(test)]
#[path = "closing_tests.rs"]
mod closing_tests;
#[cfg(test)]
#[path = "events_tests.rs"]
mod events_tests;
#[cfg(test)]
#[path = "promo_tests.rs"]
mod promo_tests;
#[cfg(test)]
#[path = "refusal_tests.rs"]
mod refusal_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[cfg(test)]
#[path = "trust_tests.rs"]
mod trust_tests;
