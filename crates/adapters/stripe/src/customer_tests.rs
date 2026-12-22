//! What the stand-in for Stripe answers about customers: each made, and each credited, once for an Idempotency-Key
//! until it forgets the key.

use std::collections::BTreeMap;

use axum::extract::{Path, RawQuery, State};
use axum::http::HeaderMap;
use serde_json::{Value, json};
use weft_ports::BillingProvider;

use super::{Answer, KEY, PLAN, Shared, allowed, form, held, missing, ok, refused, run, serve};
use crate::Stripe;

/// The balance transactions made, and the Idempotency-Keys remembered.
#[derive(Debug, Default)]
pub(super) struct Credits {
    /// Each with its customer, oldest first.
    made: Vec<(String, Value)>,
    /// Idempotency key → what was first sent under it, and the id of the transaction it made.
    keys: BTreeMap<String, (String, String)>,
}

impl Credits {
    /// Stripe keeps a key for a day.
    pub(super) fn forget_keys(&mut self) {
        self.keys.clear();
    }
}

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
    if let Some((first, existing)) = account.credits.keys.get(&key) {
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
        account.credits.keys.insert(key, (sent, id.clone()));
    }
    let amount: i64 = asked.get("amount").and_then(|amount| amount.parse().ok()).unwrap_or_default();
    let metadata: BTreeMap<&str, &str> = asked
        .iter()
        .filter_map(|(name, value)| {
            Some((name.strip_prefix("metadata[")?.strip_suffix(']')?, value.as_str()))
        })
        .collect();
    let made =
        json!({ "id": id, "object": "customer_balance_transaction", "amount": amount, "metadata": metadata });
    account.credits.made.push((customer, made.clone()));
    ok(made)
}

/// A page of a customer's balance transactions, newest first: ten unless `limit` says otherwise, from the one after
/// `starting_after`.
pub(super) async fn credits(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(customer): Path<String>,
    RawQuery(query): RawQuery,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let asked = form(&query.unwrap_or_default());
    let account = held(&account);
    if !account.customers.contains(&customer) {
        return missing(&format!("customer: '{customer}'"));
    }
    let theirs =
        account.credits.made.iter().rev().filter(|(whose, _)| *whose == customer).map(|(_, made)| made);
    let after = asked.get("starting_after");
    let mut left = theirs.skip_while(|made| after.is_some_and(|after| made["id"] != json!(after)));
    if after.is_some() {
        left.next();
    }
    let limit = asked.get("limit").and_then(|limit| limit.parse().ok()).unwrap_or(10);
    let page: Vec<&Value> = left.by_ref().take(limit).collect();
    let more = left.next().is_some();
    ok(json!({ "object": "list", "data": page, "has_more": more }))
}

/// A customer billed for years has more transactions than one page holds.
#[test]
fn a_credit_is_found_behind_more_than_a_page_of_others() {
    run(async {
        let account = Shared::default();
        held(&account).customers.push("cus_1".to_owned());
        let stripe = Stripe::at(&serve(Shared::clone(&account)).await, KEY, PLAN);
        let first = stripe.credit_balance("cus_1", 500, "rfr_1-cus_1", "Weft referral").await.unwrap();
        for n in 0..230 {
            let other = json!({ "id": format!("cbt_other_{n}"), "amount": -500, "metadata": {} });
            held(&account).credits.made.push(("cus_1".to_owned(), other));
        }
        held(&account).credits.forget_keys();
        let again = stripe.credit_balance("cus_1", 500, "rfr_1-cus_1", "Weft referral").await.unwrap();
        assert_eq!(again, first);
        assert_eq!(held(&account).credits.made.len(), 231, "and nothing more was given");
    });
}
