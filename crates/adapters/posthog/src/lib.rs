//! `Analytics` over PostHog's capture API (decision 0028): one `POST /batch/` per batch, with the project's
//! key. The key is public by design (the site's pages carry it too); it lets a caller send events, not read
//! them. The control plane's own log lines go to PostHog Logs (`logs.rs`), at the same host with the same key.

mod logs;

use std::time::Duration;

use serde_json::{Map, Value, json};
use weft_domain::Captured;
use weft_ports::{Analytics, AnalyticsError};
use weft_reach::Trust;

/// How long a batch may take, so a PostHog that does not answer never holds a blocking thread for long: every
/// operation sends one, and a pool of threads held by a silent PostHog would leave none for S3 or GitHub.
const CALL_LIMIT: Duration = Duration::from_secs(10);

/// The product every event names, in `app`.
pub const APP: &str = "weft";
/// Where the control plane's own events come from, in `source`.
pub const BACKEND: &str = "weft-backend";
/// Where the dashboard's browser errors come from, in `source`.
pub const FRONTEND: &str = "weft-frontend";
/// PostHog's event for an error (its error tracking).
pub const EXCEPTION: &str = "$exception";
/// The property of an `$exception` holding its exceptions, as a JSON list.
pub const EXCEPTION_LIST: &str = "$exception_list";
/// `lang` on a Cymbal `CustomFrame` for Rust (control plane panics and 5xx).
pub const LANG_RUST: &str = "rust";
/// `lang` on a Cymbal `CustomFrame` for JavaScript (dashboard browser errors).
pub const LANG_JAVASCRIPT: &str = "javascript";

/// One exception as PostHog's error tracking reads it: its type, its message, and where it happened.
///
/// Every frame uses `"platform": "custom"` with a non-empty `lang` and `function`, as Cymbal's
/// `CustomFrame` schema requires ([manual capture](https://posthog.com/docs/error-tracking/installation/manual)).
#[must_use]
pub fn exception_list(
    kind: &str,
    value: &str,
    handled: bool,
    lang: &str,
    context: &[(&str, String)],
) -> String {
    let frames: Vec<Value> = context
        .iter()
        .map(|(name, text)| {
            json!({
                "platform": "custom",
                "lang": lang,
                "function": name,
                "filename": text,
            })
        })
        .collect();
    let mut exception = json!({
        "type": kind,
        "value": value,
        "mechanism": { "handled": handled, "type": "generic" },
    });
    if !frames.is_empty()
        && let Some(object) = exception.as_object_mut()
    {
        object.insert("stacktrace".to_owned(), json!({ "type": "raw", "frames": frames }));
    }
    Value::Array(vec![exception]).to_string()
}

#[derive(Debug, Clone)]
pub struct PostHog {
    host: String,
    key: String,
    limit: Duration,
    trust: Trust,
}

impl PostHog {
    /// `host` is the PostHog instance, `https://us.i.posthog.com` or `https://eu.i.posthog.com`.
    pub fn new(host: &str, key: &str, trust: &Trust) -> Self {
        let host = host.trim_end_matches('/').to_owned();
        Self { host, key: key.to_owned(), limit: CALL_LIMIT, trust: trust.clone() }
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
                let mut properties: Map<String, Value> =
                    e.properties.iter().map(|(k, v)| (k.clone(), Value::from(v.as_str()))).collect();
                properties.extend(e.numbers.iter().map(|(k, n)| (k.clone(), Value::from(*n))));
                // Every event says it came from Weft's control plane, so errors and product events can be told from
                // other products' in one PostHog project. An event the dashboard's browser sent through the control
                // plane says so itself (`source: weft-frontend`).
                properties.entry("app").or_insert_with(|| Value::String(APP.to_owned()));
                properties.insert("product".to_owned(), Value::String(APP.to_owned()));
                properties.entry("source").or_insert_with(|| Value::String(BACKEND.to_owned()));
                // PostHog's error tracking reads `$exception_list` as a list, not as text: an exception carries it
                // as JSON in its properties, and it is sent as the list it is.
                if e.event == EXCEPTION
                    && let Some(Value::String(list)) = properties.get(EXCEPTION_LIST)
                    && let Ok(list @ Value::Array(_)) = serde_json::from_str::<Value>(list)
                {
                    properties.insert(EXCEPTION_LIST.to_owned(), list);
                }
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

impl PostHog {
    /// Sends `events` now, on this thread, waiting at most `limit`: for a process that is about to die, as in a
    /// panic hook, where nothing spawned would run. Answers whether PostHog took them.
    #[must_use]
    pub fn send_blocking(&self, events: &[Captured], limit: Duration) -> bool {
        if events.is_empty() {
            return true;
        }
        matches!(
            self.agent(limit).post(&format!("{}/batch/", self.host)).send_json(self.body(events)),
            Ok(response) if (200..=299).contains(&response.status().as_u16())
        )
    }

    /// A client for one call of at most `limit`, to a PostHog whose certificate its `Trust` takes (decision 2228). Its
    /// own host alone: a redirect is never followed (decision 0111).
    fn agent(&self, limit: Duration) -> ureq::Agent {
        self.trust
            .agent(|config| config.http_status_as_error(false).timeout_global(Some(limit)).max_redirects(0))
    }
}

impl Analytics for PostHog {
    async fn capture(&self, events: Vec<Captured>) -> Result<(), AnalyticsError> {
        if events.is_empty() {
            return Ok(());
        }
        let (url, body, agent) =
            (format!("{}/batch/", self.host), self.body(&events), self.agent(self.limit));
        let sent = tokio::task::spawn_blocking(move || {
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
#[cfg(test)]
#[path = "trust_tests.rs"]
mod trust_tests;
