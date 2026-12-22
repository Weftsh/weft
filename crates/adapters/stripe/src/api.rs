//! Stripe's REST API: each call made with the operator's secret key and the pinned API version, form-encoded as
//! Stripe takes it, and its answer or its error read. Calls block (`ureq`), so they run on tokio's blocking pool.

use std::time::Duration;

use serde_json::Value;
use weft_ports::{BillingError, MOST_ANSWER, text_at_most};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// The API version every call names, so what each field means never moves with the account's default
/// (decision 0087). Moving to a newer one is a change of its own, tested on its own.
pub(crate) const API_VERSION: &str = "2025-03-31.basil";

/// Stripe's API at `base`, called with the operator's secret key.
pub(crate) struct Api {
    base: String,
    key: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Call<'a> {
    Get(&'a [(&'a str, &'a str)]),
    Post(&'a [(&'a str, &'a str)]),
    /// A POST with Stripe's `Idempotency-Key` (decision 0197: referral balance credits).
    PostIdempotent {
        form: &'a [(&'a str, &'a str)],
        key: &'a str,
    },
    Delete,
}

impl Api {
    pub(crate) fn at(base: &str, key: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        Self { base: base.trim_end_matches('/').to_owned(), key: key.to_owned(), http }
    }

    /// The object Stripe answered, or why not: `NotFound` for what it has no record of (`what` names it),
    /// `Refused` with Stripe's own message for any other refusal, `Unreachable` when it could not be asked.
    pub(crate) fn call(&self, call: Call<'_>, path: &str, what: &str) -> Result<Value, BillingError> {
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {}", self.key);
        let sent = match call {
            Call::Get(query) => self
                .http
                .get(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .query_pairs(query.iter().copied())
                .call(),
            Call::Post(form) => self
                .http
                .post(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .send_form(form.iter().copied()),
            Call::PostIdempotent { form, key } => self
                .http
                .post(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .header("idempotency-key", key)
                .send_form(form.iter().copied()),
            Call::Delete => self
                .http
                .delete(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .call(),
        };
        let mut response = sent.map_err(|e| BillingError::Unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| BillingError::Unreachable(e.to_string()))?;
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(body),
            404 => Err(BillingError::NotFound(what.to_owned())),
            400..=499 => Err(BillingError::Refused(message(&body, status))),
            _ => Err(BillingError::Unreachable(message(&body, status))),
        }
    }
}

/// What Stripe said was wrong, in its own words; never the key, which it does not echo.
fn message(body: &Value, status: u16) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .map_or_else(|| format!("Stripe answered {status}"), str::to_owned)
}

/// A blocking call on tokio's blocking pool.
pub(crate) async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, BillingError> + Send + 'static,
) -> Result<T, BillingError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| BillingError::Unreachable(e.to_string()))?
}
