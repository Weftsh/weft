//! What the stand-in for Stripe answers about customers: each made, and each credited, once for an Idempotency-Key,
//! the transactions on its balance a page at a time, and the portal opened for it.

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde_json::json;

use super::{Answer, Shared, allowed, form, held, missing, no_customer, ok, refused};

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
    let sent = format!("{customer} {body}");
    if let Some((first, existing)) = account.balance_credits.get(&key) {
        if *first != sent {
            return refused(
                "Keys for idempotent requests can only be used with the same parameters they were first used with.",
            );
        }
        return ok(json!({ "id": existing, "object": "customer_balance_transaction" }));
    }
    if asked.get("currency").map(String::as_str) != Some("usd") {
        return refused("currency must be usd");
    }
    let id = account.id("cbt");
    if !key.is_empty() {
        account.balance_credits.insert(key, (sent, id.clone()));
    }
    let made = json!({ "id": id, "object": "customer_balance_transaction", "customer": customer,
        "amount": asked["amount"].parse::<i64>().unwrap(), "currency": "usd", "description": asked.get("description") });
    account.transactions.entry(customer).or_default().insert(0, made.clone());
    ok(made)
}

pub(super) async fn transactions(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(customer): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let account = held(&account);
    if !account.customers.contains(&customer) {
        return missing(&format!("customer: '{customer}'"));
    }
    let asked = |name: &str| query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    let all = account.transactions.get(&customer).map(Vec::as_slice).unwrap_or_default();
    let from =
        asked("starting_after").map_or(0, |after| all.iter().position(|t| t["id"] == after).unwrap() + 1);
    let limit = asked("limit").map_or(10, |limit| limit.parse().unwrap());
    assert!((1..=100).contains(&limit), "Stripe lists 100 at most on a page, asked for {limit}");
    let until = all.len().min(from + limit);
    ok(json!({ "object": "list", "data": all[from..until], "has_more": until < all.len() }))
}

pub(super) async fn portal(State(account): State<Shared>, headers: HeaderMap, body: String) -> Answer {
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
