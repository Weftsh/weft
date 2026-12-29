//! `ComputeProvider` over three clouds' REST APIs (decision 0021): DigitalOcean, Hetzner and Vultr, their servers
//! and the addresses they move between servers (decision 0086). They differ in paths and payloads only, so they
//! share one HTTP client here; none has an SDK to keep behind the port. Calls run on tokio's blocking pool, since
//! `ureq` blocks.

/// `ComputeProvider`'s address calls, each run off the executor through `$module`'s function of the same job.
macro_rules! address_calls {
    ($module:ident) => {
        async fn create_address(
            &self,
            token: &str,
            region: &str,
            label: &str,
        ) -> Result<weft_ports::FloatingAddress, ProviderError> {
            let (api, token, region, label) =
                (self.api.clone(), token.to_owned(), region.to_owned(), label.to_owned());
            blocking(move || $module::create(&api, &token, &region, &label)).await
        }

        async fn addresses(&self, token: &str) -> Result<Vec<weft_ports::FloatingAddress>, ProviderError> {
            let (api, token) = (self.api.clone(), token.to_owned());
            blocking(move || $module::list(&api, &token)).await
        }

        async fn address(&self, token: &str, id: &str) -> Result<weft_ports::FloatingAddress, ProviderError> {
            let (api, token, id) = (self.api.clone(), token.to_owned(), id.to_owned());
            blocking(move || $module::get(&api, &token, &id)).await
        }

        async fn route_address(&self, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
            let (api, token, id, machine) =
                (self.api.clone(), token.to_owned(), id.to_owned(), machine.to_owned());
            blocking(move || $module::route(&api, &token, &id, &machine)).await
        }

        async fn delete_address(&self, token: &str, id: &str) -> Result<(), ProviderError> {
            let (api, token, id) = (self.api.clone(), token.to_owned(), id.to_owned());
            blocking(move || $module::delete(&api, &token, &id)).await
        }
    };
}

mod digitalocean;
mod digitalocean_ips;
mod hetzner;
mod hetzner_ips;
mod pages;
mod sizes;
mod vultr;
mod vultr_ips;

use std::time::Duration;

use serde::de::DeserializeOwned;
use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{MOST_ANSWER, ProviderError, text_at_most};

pub use digitalocean::{API as DIGITALOCEAN_API, DigitalOcean};
pub use hetzner::{API as HETZNER_API, Hetzner};
pub use vultr::{API as VULTR_API, Vultr};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// One provider's API at `base`, called with a customer's token.
#[derive(Clone)]
struct Api {
    base: String,
    http: ureq::Agent,
    /// The provider's name, for messages.
    name: &'static str,
    /// How it answers a list.
    lists: pages::Lists,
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
    fn at(base: &str, name: &'static str, lists: pages::Lists) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own. One kept for the next may be closed by the provider just as that
            // call is written on it, and nobody knows then whether a server was made or removed (#2234).
            .max_idle_connections(0)
            .user_agent("weft-autoscaler")
            .build()
            .into();
        Self { base: base.trim_end_matches('/').to_owned(), http, name, lists }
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
            ("POST", None) => self.http.post(&url).header("authorization", &auth).send_empty(),
            ("DELETE", _) => self.http.delete(&url).header("authorization", &auth).call(),
            _ => self.http.get(&url).header("authorization", &auth).call(),
        }
        .map_err(unreachable)?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| ProviderError::Unavailable(format!("{}: {e}", self.name)))?;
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

/// An address as a provider wrote it, or says it answered something unexpected.
fn ip(text: &str, name: &str) -> Result<core::net::IpAddr, ProviderError> {
    text.parse()
        .map_err(|_| ProviderError::Unavailable(format!("{name} gave an address Weft cannot read: {text}")))
}

/// The id a provider gave a machine, or says it answered something unexpected: a machine with no id could never be
/// asked about again.
fn machine_id(text: &str, name: &str) -> Result<MachineId, ProviderError> {
    MachineId::parse(text)
        .map_err(|e| ProviderError::Unavailable(format!("{name} answered something else: {e}")))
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

/// Region names as `regions` answers them: sorted, each once.
fn named(regions: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut regions: Vec<String> = regions.into_iter().collect();
    regions.sort();
    regions.dedup();
    regions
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

#[cfg(test)]
mod leftovers;

#[cfg(test)]
#[cfg(feature = "clouds")]
#[path = "clouds_tests.rs"]
mod clouds_tests;
