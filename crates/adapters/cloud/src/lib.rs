//! `ComputeProvider` over three clouds' REST APIs (decision 0021): DigitalOcean, Hetzner and Vultr. They
//! differ in paths and payloads only, so they share one HTTP client here; none has an SDK to keep behind the
//! port. Calls run on tokio's blocking pool, since `ureq` blocks.

mod digitalocean;
mod hetzner;
mod vultr;

use std::time::Duration;

use serde::de::DeserializeOwned;
use weft_domain::MonthlyPrice;
use weft_ports::ProviderError;

pub use digitalocean::DigitalOcean;
pub use hetzner::Hetzner;
pub use vultr::Vultr;

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// One provider's API at `base`, called with a customer's token.
#[derive(Clone)]
struct Api {
    base: String,
    http: ureq::Agent,
    /// The provider's name, for messages.
    name: &'static str,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

/// What a call came back with: its status and its body, read as JSON when there is one.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

impl Api {
    fn at(base: &str, name: &'static str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            .user_agent("weft-autoscaler")
            .build()
            .into();
        Self { base: base.trim_end_matches('/').to_owned(), http, name }
    }

    fn call(
        &self,
        method: &str,
        token: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<Answer, ProviderError> {
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {token}");
        let unreachable = |e: ureq::Error| ProviderError::Unavailable(format!("{}: {e}", self.name));
        let mut response = match (method, body) {
            ("POST", Some(body)) => self.http.post(&url).header("authorization", &auth).send_json(body),
            ("DELETE", _) => self.http.delete(&url).header("authorization", &auth).call(),
            _ => self.http.get(&url).header("authorization", &auth).call(),
        }
        .map_err(unreachable)?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        Ok(Answer { status, body })
    }

    /// The answer to a call that should succeed, or the error its status and message say.
    fn ok(
        &self,
        answer: Answer,
        what: &str,
        message: impl Fn(&serde_json::Value) -> Option<String>,
    ) -> Result<serde_json::Value, ProviderError> {
        let said =
            || message(&answer.body).unwrap_or_else(|| format!("{} answered {}", self.name, answer.status));
        match answer.status {
            200..=299 => Ok(answer.body),
            401 | 403 => Err(ProviderError::Refused(said())),
            404 => Err(ProviderError::NotFound(what.to_owned())),
            400 | 409 | 412 | 422 => Err(ProviderError::Rejected(said())),
            _ => Err(ProviderError::Unavailable(said())),
        }
    }
}

/// Reads `value` as `T`, or says the provider answered something unexpected.
fn read<T: DeserializeOwned>(value: serde_json::Value, name: &str) -> Result<T, ProviderError> {
    serde_json::from_value(value)
        .map_err(|e| ProviderError::Unavailable(format!("{name} answered something else: {e}")))
}

/// A monthly price a provider wrote as a JSON number (`24.0`) or a decimal string (`"4.5101000000"`).
fn price(amount: &serde_json::Value, currency: &str, name: &str) -> Result<MonthlyPrice, ProviderError> {
    let text = match amount {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        _ => String::new(),
    };
    MonthlyPrice::from_decimal(&text, currency)
        .ok_or_else(|| ProviderError::Unavailable(format!("{name} gave a price Weft cannot read: {amount}")))
}

/// Runs a blocking call off the async executor.
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, ProviderError> + Send + 'static,
) -> Result<T, ProviderError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| ProviderError::Unavailable(e.to_string()))?
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
