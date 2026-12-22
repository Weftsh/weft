//! Credits on a customer's balance (decision 0198), each given once for its key, however long ago it was first asked for.
//! Stripe answers an `Idempotency-Key` with what it first gave for a day, then takes the key as new: so a credit names its
//! key in its metadata, and is looked for there before it is asked for.

use serde_json::Value;
use weft_ports::BillingError;

use crate::api::{Api, Call};

/// The metadata a credit names its key in.
const KEY: &str = "weft_credit";

/// How many pages of a customer's transactions are read at most, newest first, a hundred on each: one with more than that
/// has been billed for longer than any credit waits to be recorded.
const MOST_PAGES: usize = 50;

pub(crate) struct Credit {
    pub(crate) customer: String,
    pub(crate) cents: u64,
    pub(crate) key: String,
    pub(crate) description: String,
}

impl Credit {
    /// What Stripe adds to the balance, which is what the customer owes: a credit takes off it.
    fn amount(&self) -> i64 {
        -i64::try_from(self.cents).unwrap_or(i64::MAX)
    }
}

impl Api {
    /// The id of the transaction that gave `credit`, now or whenever it was first asked for.
    pub(crate) fn credit(&self, credit: &Credit) -> Result<String, BillingError> {
        let path = format!("/v1/customers/{}/balance_transactions", credit.customer);
        self.credit_at(&path, credit).map_err(|error| match error {
            // The path names the customer and nothing else.
            BillingError::NotFound(_) => {
                BillingError::NoCustomer(format!("No such customer: '{}'", credit.customer))
            }
            error => error,
        })
    }

    fn credit_at(&self, path: &str, credit: &Credit) -> Result<String, BillingError> {
        if let Some(given) = self.given(path, credit)? {
            return Ok(given);
        }
        let amount = credit.amount().to_string();
        let metadata = format!("metadata[{KEY}]");
        let form = [
            ("amount", amount.as_str()),
            ("currency", "usd"),
            ("description", credit.description.as_str()),
            (metadata.as_str(), credit.key.as_str()),
        ];
        id(&self.call(Call::PostIdempotent { form: &form, key: &credit.key }, path, "customer")?)
    }

    /// The transaction made under `credit`'s key before, if any.
    fn given(&self, path: &str, credit: &Credit) -> Result<Option<String>, BillingError> {
        let mut after: Option<String> = None;
        for _ in 0..MOST_PAGES {
            let mut query = vec![("limit", "100")];
            query.extend(after.as_deref().map(|after| ("starting_after", after)));
            let page = self.call(Call::Get(&query), path, "customer")?;
            let made = page.get("data").and_then(Value::as_array).ok_or_else(|| no("list of them"))?;
            let named = |made: &&Value| {
                made.get("metadata").and_then(|m| m.get(KEY)).and_then(Value::as_str) == Some(&credit.key)
            };
            if let Some(made) = made.iter().find(named) {
                if made.get("amount").and_then(Value::as_i64) != Some(credit.amount()) {
                    return Err(BillingError::Refused(format!(
                        "{} was given for another amount",
                        credit.key
                    )));
                }
                return id(made).map(Some);
            }
            match (page.get("has_more").and_then(Value::as_bool), made.last()) {
                (Some(true), Some(last)) => after = Some(id(last)?),
                (Some(false), _) => return Ok(None),
                _ => return Err(no("whole list of them")),
            }
        }
        Err(BillingError::Refused(format!(
            "{} has more balance transactions than Weft reads",
            credit.customer
        )))
    }
}

fn no(what: &str) -> BillingError {
    BillingError::Refused(format!("Stripe gave no {what} for a customer's balance transactions"))
}

fn id(made: &Value) -> Result<String, BillingError> {
    made.get("id").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| no("id"))
}
