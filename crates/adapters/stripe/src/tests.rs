//! The adapter against a stand-in for Stripe's API in this process, which answers as Stripe does for the calls
//! Weft makes and refuses any without the key or the pinned version; the `BillingProvider` contract runs on it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use weft_ports::BillingProvider;
use weft_testkit::billing_provider::StripeHost;

use super::*;

#[path = "customer_tests.rs"]
mod customers;

pub(super) const KEY: &str = "sk_test_stand_in";
pub(super) const PLAN: &str = "price_plan";

#[derive(Debug, Default)]
pub(super) struct Account {
    pub(super) sessions: BTreeMap<String, Value>,
    pub(super) subscriptions: BTreeMap<String, Value>,
    customers: Vec<String>,
    /// Idempotency key → what was first sent under it, and the balance transaction's id.
    balance_credits: BTreeMap<String, (String, String)>,
    /// The customer made under each Idempotency-Key.
    customers_made: BTreeMap<String, String>,
    pub(super) promo_codes: Vec<Value>,
    next: u64,
}

impl Account {
    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}_{}", self.next)
    }
}

pub(super) type Shared = Arc<Mutex<Account>>;
pub(super) type Answer = (StatusCode, axum::Json<Value>);

pub(super) fn held(account: &Shared) -> std::sync::MutexGuard<'_, Account> {
    account.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn ok(value: Value) -> Answer {
    (StatusCode::OK, axum::Json(value))
}

pub(super) fn missing(what: &str) -> Answer {
    let error = json!({ "error": { "type": "invalid_request_error", "code": "resource_missing",
        "message": format!("No such {what}") } });
    (StatusCode::NOT_FOUND, axum::Json(error))
}

/// The customer a form names is not there: a 400, as every parameter that is wrong.
fn no_customer(customer: &str) -> Answer {
    let error = json!({ "error": { "type": "invalid_request_error", "code": "resource_missing", "param": "customer",
        "message": format!("No such customer: '{customer}'") } });
    (StatusCode::BAD_REQUEST, axum::Json(error))
}

fn refused(message: &str) -> Answer {
    (
        StatusCode::BAD_REQUEST,
        axum::Json(json!({ "error": { "type": "invalid_request_error", "message": message } })),
    )
}

/// Stripe takes the secret key as a bearer token, and every call names the version it was written for.
pub(super) fn allowed(headers: &HeaderMap) -> Result<(), Answer> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    if header("authorization") != format!("Bearer {KEY}") {
        return Err((
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({ "error": { "message": "Invalid API Key" } })),
        ));
    }
    if header("stripe-version") != api::API_VERSION {
        return Err(refused("this stand-in answers the pinned version only"));
    }
    Ok(())
}

/// A form body as browsers and ureq send it.
pub(super) fn form(body: &str) -> BTreeMap<String, String> {
    let decode = |s: &str| {
        let bytes = s.replace('+', " ").into_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match (bytes[i], bytes.get(i + 1..i + 3)) {
                (b'%', Some(hex)) => {
                    out.push(u8::from_str_radix(std::str::from_utf8(hex).unwrap(), 16).unwrap());
                    i += 3;
                }
                (b, _) => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        String::from_utf8(out).unwrap()
    };
    body.split('&').filter_map(|pair| pair.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

async fn price(State(_): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    if id != PLAN {
        return missing(&format!("price: '{id}'"));
    }
    ok(
        json!({ "id": PLAN, "object": "price", "currency": "usd", "billing_scheme": "tiered", "tiers_mode": "graduated",
        "recurring": { "interval": "month", "interval_count": 1, "usage_type": "licensed" },
        "tiers": [{ "up_to": 2, "flat_amount": 500, "unit_amount": 0 }, { "up_to": null, "flat_amount": null, "unit_amount": 300 }] }),
    )
}

async fn promotion_codes(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(query): Query<Vec<(String, String)>>,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let code = query.iter().find(|(k, _)| k == "code").map(|(_, v)| v.as_str()).unwrap_or_default();
    let active_only = query.iter().any(|(k, v)| k == "active" && v == "true");
    let data: Vec<Value> = held(&account)
        .promo_codes
        .iter()
        .filter(|p| p["code"].as_str().is_some_and(|c| c.eq_ignore_ascii_case(code)))
        .filter(|p| !active_only || p["active"].as_bool() == Some(true))
        .cloned()
        .collect();
    ok(json!({ "object": "list", "data": data }))
}

async fn start_checkout(State(account): State<Shared>, headers: HeaderMap, body: String) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let asked = form(&body);
    if asked.get("mode").map(String::as_str) != Some("subscription") {
        return refused("mode must be subscription");
    }
    if asked.get("line_items[0][price]").map(String::as_str) != Some(PLAN) {
        return refused("No such price");
    }
    if asked.contains_key("allow_promotion_codes") && asked.contains_key("discounts[0][promotion_code]") {
        return refused("You may only specify one of these parameters: allow_promotion_codes, discounts");
    }
    let mut account = held(&account);
    if let Some(gone) = asked.get("customer").filter(|customer| !account.customers.contains(customer)) {
        return no_customer(gone);
    }
    let id = account.id("cs");
    let session = json!({ "id": id, "object": "checkout.session", "status": "open",
        "url": format!("https://checkout.stripe.test/c/pay/{id}"),
        "client_reference_id": asked.get("client_reference_id"), "customer": asked.get("customer"),
        "subscription": null, "metadata": {},
        "x_quantity": asked.get("line_items[0][quantity]").and_then(|q| q.parse::<u64>().ok()),
        "x_team": asked.get("subscription_data[metadata][weft_team]"),
        "x_allow_promotion_codes": asked.get("allow_promotion_codes"),
        "x_payment_method_collection": asked.get("payment_method_collection"),
        "x_discount_promotion_code": asked.get("discounts[0][promotion_code]") });
    account.sessions.insert(id, session.clone());
    ok(session)
}

async fn read_checkout(State(account): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    held(&account).sessions.get(&id).cloned().map_or_else(|| missing("checkout session"), ok)
}

async fn expire_checkout(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let mut account = held(&account);
    let Some(session) = account.sessions.get_mut(&id) else { return missing("checkout session") };
    if session["status"] != "open" {
        return refused("Only Checkout Sessions with a status in [\"open\"] can be expired.");
    }
    session["status"] = json!("expired");
    session["url"] = Value::Null;
    ok(session.clone())
}

async fn read_subscription(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    held(&account).subscriptions.get(&id).cloned().map_or_else(|| missing("subscription"), ok)
}

async fn update_subscription(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: String,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let asked = form(&body);
    let mut account = held(&account);
    let Some(found) = account.subscriptions.get_mut(&id) else { return missing("subscription") };
    if found["status"] == "canceled" {
        return refused("A canceled subscription can only update its cancellation_details and metadata.");
    }
    let item = asked.get("items[0][id]").map(String::as_str);
    let mut items = found["items"]["data"].as_array_mut().unwrap().iter_mut();
    let Some(item) = items.find(|i| i["id"].as_str() == item) else { return refused("No such item") };
    if asked.get("proration_behavior").map(String::as_str) != Some("create_prorations") {
        return refused("not prorated");
    }
    let Some(quantity) = asked.get("items[0][quantity]").and_then(|q| q.parse::<u64>().ok()) else {
        return refused("Invalid integer");
    };
    item["quantity"] = json!(quantity);
    ok(found.clone())
}

async fn cancel(State(account): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let mut account = held(&account);
    let Some(found) = account.subscriptions.get_mut(&id) else { return missing("subscription") };
    found["status"] = json!("canceled");
    ok(found.clone())
}

async fn portal(State(account): State<Shared>, headers: HeaderMap, body: String) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let asked = form(&body);
    let mut account = held(&account);
    let customer = asked.get("customer").cloned().unwrap_or_default();
    if !account.customers.contains(&customer) {
        return no_customer(&customer);
    }
    let id = account.id("bps");
    ok(
        json!({ "id": id, "object": "billing_portal.session", "url": format!("https://billing.stripe.test/p/session/{id}") }),
    )
}

/// The stand-in and the adapter pointed at it, which a test pays at and moves as Stripe would.
pub(super) struct Hosted {
    pub(super) stripe: Stripe,
    pub(super) account: Shared,
}

impl BillingProvider for Hosted {
    async fn price(&self, id: &str) -> Result<weft_domain::PriceTiers, weft_ports::BillingError> {
        self.stripe.price(id).await
    }
    async fn takes_code(&self, code: &str) -> Result<(), weft_ports::BillingError> {
        self.stripe.takes_code(code).await
    }
    async fn start_checkout(
        &self,
        c: &weft_ports::NewCheckout,
    ) -> Result<CheckoutSession, weft_ports::BillingError> {
        self.stripe.start_checkout(c).await
    }
    async fn checkout(&self, id: &str) -> Result<CheckoutSession, weft_ports::BillingError> {
        self.stripe.checkout(id).await
    }
    async fn expire_checkout(&self, id: &str) -> Result<CheckoutSession, weft_ports::BillingError> {
        self.stripe.expire_checkout(id).await
    }
    async fn subscription(&self, id: &str) -> Result<Subscription, weft_ports::BillingError> {
        self.stripe.subscription(id).await
    }
    async fn set_quantity(&self, s: &str, i: &str, q: u64) -> Result<Subscription, weft_ports::BillingError> {
        self.stripe.set_quantity(s, i, q).await
    }
    async fn cancel(&self, s: &str) -> Result<Subscription, weft_ports::BillingError> {
        self.stripe.cancel(s).await
    }
    async fn portal(&self, c: &str, r: &str) -> Result<String, weft_ports::BillingError> {
        self.stripe.portal(c, r).await
    }
    async fn make_customer(
        &self,
        team: &weft_domain::TeamId,
        gone: Option<&str>,
    ) -> Result<String, weft_ports::BillingError> {
        self.stripe.make_customer(team, gone).await
    }
    async fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        key: &str,
        description: &str,
    ) -> Result<String, weft_ports::BillingError> {
        self.stripe.credit_balance(customer, cents, key, description).await
    }
}

impl StripeHost for Hosted {
    fn plan_price(&self) -> String {
        PLAN.to_owned()
    }

    fn pay(&self, session: &str) {
        let mut account = held(&self.account);
        let Some(open) = account.sessions.get(session).cloned() else { return };
        if open["status"] != "open" {
            return;
        }
        let customer = open["customer"].as_str().map_or_else(|| account.id("cus"), str::to_owned);
        account.customers.push(customer.clone());
        let (id, item) = (account.id("sub"), account.id("si"));
        let subscription = json!({ "id": id, "object": "subscription", "customer": customer, "status": "active",
            "cancel_at_period_end": false, "metadata": { "weft_team": open["x_team"] },
            "items": { "data": [{ "id": item, "quantity": open["x_quantity"], "current_period_end": 1_767_225_600 }] } });
        account.subscriptions.insert(id.clone(), subscription);
        let done = account.sessions.get_mut(session).unwrap();
        done["status"] = json!("complete");
        done["subscription"] = json!(id);
        done["customer"] = json!(customer);
    }

    fn set_status(&self, subscription: &str, status: &str) {
        if let Some(found) = held(&self.account).subscriptions.get_mut(subscription) {
            found["status"] = json!(status);
        }
    }

    fn delete_customer(&self, customer: &str) {
        let mut account = held(&self.account);
        account.customers.retain(|kept| kept != customer);
        for theirs in account.subscriptions.values_mut().filter(|s| s["customer"] == customer) {
            theirs["status"] = json!("canceled");
        }
    }

    fn expire(&self, session: &str) {
        if let Some(open) = held(&self.account).sessions.get_mut(session) {
            open["status"] = json!("expired");
            open["url"] = Value::Null;
        }
    }
}

pub(super) async fn serve(account: Shared) -> String {
    let app = Router::new()
        .route("/v1/prices/{id}", get(price))
        .route("/v1/promotion_codes", get(promotion_codes))
        .route("/v1/checkout/sessions", post(start_checkout))
        .route("/v1/checkout/sessions/{id}", get(read_checkout))
        .route("/v1/checkout/sessions/{id}/expire", post(expire_checkout))
        .route("/v1/subscriptions/{id}", get(read_subscription).post(update_subscription).delete(cancel))
        .route("/v1/billing_portal/sessions", post(portal))
        .route("/v1/customers", post(customers::create))
        .route("/v1/customers/{id}/balance_transactions", post(customers::credit))
        .with_state(account);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

pub(super) async fn make() -> (Hosted, ()) {
    let account = Shared::default();
    let base = serve(Arc::clone(&account)).await;
    (Hosted { stripe: Stripe::at(&base, KEY, PLAN), account }, ())
}

pub(super) fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::billing_provider_contract!(async make(), run);
