//! What the stand-in for Stripe answers about customers: each made, and each credited, once for an Idempotency-Key.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde_json::json;

use super::{Answer, Shared, allowed, form, held, missing, ok, refused};

pub(super) async fn create(State(account): State<Shared>, headers: HeaderMap, _body: String) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let key = headers.get("idempotency-key").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let mut account = held(&account);
    if let Some(made) = account.customers_made.get(&key) {
        return ok(json!({ "id": made, "object": "customer" }));
    }
    let id = account.id("cus");
    account.customers.push(id.clone());
    if !key.is_empty() {
        account.customers_made.insert(key, id.clone());
    }
    ok(json!({ "id": id, "object": "customer" }))
}

pub(super) async fn credit(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(customer): Path<String>,
    body: String,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let key = headers.get("idempotency-key").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let asked = form(&body);
    let mut account = held(&account);
    if !account.customers.contains(&customer) {
        return missing(&format!("customer: '{customer}'"));
    }
    if let Some(existing) = account.balance_credits.get(&key) {
        return ok(json!({ "id": existing, "object": "customer_balance_transaction" }));
    }
    if asked.get("currency").map(String::as_str) != Some("usd") {
        return refused("currency must be usd");
    }
    let id = account.id("cbt");
    if !key.is_empty() {
        account.balance_credits.insert(key, id.clone());
    }
    ok(json!({ "id": id, "object": "customer_balance_transaction", "amount": asked.get("amount") }))
}
