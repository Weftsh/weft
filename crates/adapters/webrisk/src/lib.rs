//! `UrlReputation` over Google's Web Risk API (decision 0089): `GET /v1/uris:search` for the three threats an app is
//! taken down for, with the operator's API key in the `x-goog-api-key` header, so it is never part of a URL that an
//! error or a log could carry. The key is not in `Debug` either. Calls block (`ureq`), so they run on tokio's
//! blocking pool.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use weft_domain::reputation::Threat;
use weft_ports::{MOST_ANSWER, ReputationError, UrlReputation, text_at_most};
use weft_reach::Trust;

/// Google's own Web Risk API.
pub const API: &str = "https://webrisk.googleapis.com";

const CALL_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct WebRisk {
    inner: Arc<Inner>,
}

struct Inner {
    base: String,
    key: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for WebRisk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRisk").field("base", &self.inner.base).finish_non_exhaustive()
    }
}

impl WebRisk {
    /// Web Risk, asked with the operator's API key.
    pub fn new(key: &str, trust: &Trust) -> Self {
        Self::at(API, key, trust)
    }

    /// The same, at the API at `base` (a stand-in, in tests and hand runs).
    pub fn at(base: &str, key: &str, trust: &Trust) -> Self {
        // Each call on a connection of its own (#2234), to a server whose certificate `trust` takes (decision 2228).
        let http = trust.agent(|config| {
            config
                .http_status_as_error(false)
                .timeout_global(Some(CALL_LIMIT))
                // Its own host alone: ureq keeps every header but Authorization on a redirect, the key's included
                // (decision 0111).
                .max_redirects(0)
                .user_agent("weft-control-plane")
        });
        let inner = Inner { base: base.trim_end_matches('/').to_owned(), key: key.to_owned(), http };
        Self { inner: Arc::new(inner) }
    }
}

impl Inner {
    fn search(&self, url: &str) -> Result<Vec<Threat>, ReputationError> {
        let mut query: Vec<(&str, &str)> =
            Threat::ALL.iter().map(|t| ("threatTypes", t.api_name())).collect();
        query.push(("uri", url));
        let sent = self
            .http
            .get(&format!("{}/v1/uris:search", self.base))
            .header("x-goog-api-key", &self.key)
            .query_pairs(query)
            .call();
        // ureq's own error names the host it could not reach, never a header.
        let mut response = sent.map_err(|e| ReputationError::Unavailable(e.to_string()))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| ReputationError::Unavailable(e.to_string()))?;
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(threats(&body)),
            400..=499 => Err(ReputationError::Refused(message(&body, status))),
            _ => Err(ReputationError::Unavailable(message(&body, status))),
        }
    }
}

/// What a `uris:search` answer lists: nothing for `{}`, and only the threats Weft knows of.
fn threats(body: &Value) -> Vec<Threat> {
    let names = body.pointer("/threat/threatTypes").and_then(Value::as_array);
    let mut threats: Vec<Threat> =
        names.into_iter().flatten().filter_map(Value::as_str).filter_map(Threat::from_api_name).collect();
    threats.sort_unstable();
    threats.dedup();
    threats
}

/// What Google said was wrong, in its own words; never the key, which it does not echo.
fn message(body: &Value, status: u16) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .map_or_else(|| format!("Web Risk answered {status}"), str::to_owned)
}

impl UrlReputation for WebRisk {
    async fn listed(&self, url: &str) -> Result<Vec<Threat>, ReputationError> {
        let (inner, url) = (Arc::clone(&self.inner), url.to_owned());
        tokio::task::spawn_blocking(move || inner.search(&url))
            .await
            .map_err(|e| ReputationError::Unavailable(e.to_string()))?
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod closing_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[cfg(test)]
#[path = "trust_tests.rs"]
mod trust_tests;
