//! `Analytics` over PostHog's capture API (decision 0028): one `POST /batch/` per batch, with the project's
//! key. The key is public by design (the site's pages carry it too); it lets a caller send events, not read
//! them.

use std::time::Duration;

use serde_json::{Map, Value, json};
use weft_domain::Captured;
use weft_ports::{Analytics, AnalyticsError};

/// How long a batch may take, so a PostHog that does not answer never holds a blocking thread for long: every
/// operation sends one, and a pool of threads held by a silent PostHog would leave none for S3 or GitHub.
const CALL_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct PostHog {
    host: String,
    key: String,
    limit: Duration,
}

impl PostHog {
    /// `host` is the PostHog instance, `https://us.i.posthog.com` or `https://eu.i.posthog.com`.
    pub fn new(host: &str, key: &str) -> Self {
        Self { host: host.trim_end_matches('/').to_owned(), key: key.to_owned(), limit: CALL_LIMIT }
    }

    /// Gives each batch `limit` to be sent and answered in, in place of ten seconds.
    #[must_use]
    pub fn with_limit(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }

    /// The request's body.
    fn body(&self, events: &[Captured]) -> Value {
        let batch: Vec<Value> = events
            .iter()
            .map(|e| {
                let properties: Map<String, Value> =
                    e.properties.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
                json!({
                    "event": e.event,
                    "distinct_id": e.distinct_id,
                    "properties": properties,
                    "timestamp": e.at.iso8601(),
                })
            })
            .collect();
        json!({ "api_key": self.key, "batch": batch })
    }
}

impl Analytics for PostHog {
    async fn capture(&self, events: Vec<Captured>) -> Result<(), AnalyticsError> {
        if events.is_empty() {
            return Ok(());
        }
        let (url, body, limit) = (format!("{}/batch/", self.host), self.body(&events), self.limit);
        let sent = tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_global(Some(limit))
                // Its own host alone: a redirect is never followed (decision 0111).
                .max_redirects(0)
                .build()
                .into();
            agent.post(&url).send_json(&body).map(|response| response.status().as_u16())
        })
        .await
        .map_err(|e| AnalyticsError::Unavailable(e.to_string()))?;
        match sent {
            Ok(200..=299) => Ok(()),
            Ok(status) => Err(AnalyticsError::Unavailable(format!("PostHog answered {status}"))),
            Err(error) => Err(AnalyticsError::Unavailable(error.to_string())),
        }
    }
}

#[cfg(test)]
#[cfg(feature = "posthog")]
#[path = "project_tests.rs"]
mod project_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
