//! `Analytics` over PostHog's capture API (decision 0028): one `POST /batch/` per batch, with the project's
//! key. The key is public by design (the site's pages carry it too); it lets a caller send events, not read
//! them.

use serde_json::{Map, Value, json};
use weft_domain::{Captured, Timestamp};
use weft_ports::{Analytics, AnalyticsError};

#[derive(Debug, Clone)]
pub struct PostHog {
    host: String,
    key: String,
}

impl PostHog {
    /// `host` is the PostHog instance, `https://us.i.posthog.com` or `https://eu.i.posthog.com`.
    pub fn new(host: &str, key: &str) -> Self {
        Self { host: host.trim_end_matches('/').to_owned(), key: key.to_owned() }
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
                    "timestamp": iso(e.at),
                })
            })
            .collect();
        json!({ "api_key": self.key, "batch": batch })
    }
}

/// `2026-12-02T14:03:05.123Z`, from milliseconds since the epoch (the proleptic Gregorian calendar).
pub fn iso(at: Timestamp) -> String {
    let millis = at.as_millis();
    let (days, rest) = (millis / 86_400_000, millis % 86_400_000);
    // Days since 1970-01-01 to a civil date: Howard Hinnant's algorithm, for non-negative days.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (hours, minutes, seconds, ms) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000);
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{ms:03}Z")
}

impl Analytics for PostHog {
    async fn capture(&self, events: Vec<Captured>) -> Result<(), AnalyticsError> {
        if events.is_empty() {
            return Ok(());
        }
        let (url, body) = (format!("{}/batch/", self.host), self.body(&events));
        let sent = tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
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
#[path = "tests.rs"]
mod tests;
