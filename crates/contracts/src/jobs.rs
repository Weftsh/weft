//! Background jobs on the wire (decision 0057): one to queue, and a project's jobs as listed.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use weft_domain::{BackgroundJob, DeliveryState, Outcome};

/// A job to queue. The CLI and MCP send every input as text; an app calling the API from its own code may send
/// `payload` as any JSON value and `delay` and `attempts` as numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EnqueueJob {
    pub path: String,
    /// Text is sent as it is; any other JSON value as its JSON text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    /// Seconds before the first delivery.
    #[serde(default, deserialize_with = "text_or_number", skip_serializing_if = "Option::is_none")]
    pub delay: Option<String>,
    /// How many times at most it is delivered.
    #[serde(default, deserialize_with = "text_or_number", skip_serializing_if = "Option::is_none")]
    pub attempts: Option<String>,
}

impl EnqueueJob {
    /// The body each delivery carries: text as it is, any other value as its JSON text, nothing as empty.
    pub fn body(&self) -> String {
        match &self.payload {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(value) => value.to_string(),
        }
    }
}

/// A number or text, kept as the text a person would write; anything else is refused.
fn text_or_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(Value::Number(number)) => Ok(Some(number.to_string())),
        Some(_) => Err(serde::de::Error::custom("expected a number")),
    }
}

/// How a job's last delivery went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LastDeliveryView {
    /// When it was reported, or when its lease ran out with no report, in milliseconds since the Unix epoch.
    pub at: u64,
    /// Which attempt it was, from 1.
    pub attempt: u32,
    /// The app's answer; none if it did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Why no answer came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// A job, as `jobs.enqueue` answers and `jobs.list` lists it: never its payload, which is the app's data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct JobView {
    pub id: String,
    pub path: String,
    /// `waiting`, `delivering`, `done` or `dead`.
    pub state: String,
    /// The payload's size, in bytes.
    pub size: u64,
    /// How many deliveries it has had, and may have at most.
    pub attempts: u32,
    pub max_attempts: u32,
    /// When it was queued, in milliseconds since the Unix epoch.
    pub created_at: u64,
    /// When it is next due while it waits, or when its delivery's lease ends while it is delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<u64>,
    /// When it was done, or died.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<LastDeliveryView>,
}

impl JobView {
    pub fn of(job: &BackgroundJob) -> Self {
        let delivery = &job.delivery;
        let (due, settled_at) = match &delivery.state {
            DeliveryState::Waiting { due } => (Some(due.as_millis()), None),
            DeliveryState::Delivering { until, .. } => (Some(until.as_millis()), None),
            DeliveryState::Done { at } | DeliveryState::Dead { at } => (None, Some(at.as_millis())),
        };
        let last = delivery.last.as_ref().map(|last| {
            let (status, why) = match &last.outcome {
                Outcome::Answered(status) => (Some(*status), None),
                Outcome::Unanswered(why) => (None, Some(why.clone())),
            };
            LastDeliveryView { at: last.at.as_millis(), attempt: last.attempt, status, why }
        });
        Self {
            id: job.id.to_string(),
            path: job.path.as_str().to_owned(),
            state: delivery.state.word().to_owned(),
            size: u64::try_from(job.payload.len()).unwrap_or(u64::MAX),
            attempts: delivery.attempts,
            max_attempts: delivery.max_attempts,
            created_at: job.created_at.as_millis(),
            due,
            settled_at,
            last,
        }
    }
}

/// A project's latest jobs, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct JobList {
    pub project: String,
    pub jobs: Vec<JobView>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sends_text_as_it_is_and_any_other_value_as_its_json() {
        let asked = |payload: Value| EnqueueJob {
            path: "/a".to_owned(),
            payload: Some(payload),
            delay: None,
            attempts: None,
        };
        assert_eq!(asked(json!("secret=hunter2")).body(), "secret=hunter2");
        assert_eq!(asked(json!({"to": "ada"})).body(), r#"{"to":"ada"}"#);
        assert_eq!(asked(json!(null)).body(), "");
    }

    #[test]
    fn takes_delay_and_attempts_as_numbers_or_text_and_nothing_else() {
        let read = |body: Value| serde_json::from_value::<EnqueueJob>(body);
        let numbers = read(json!({"path": "/a", "delay": 60, "attempts": 2})).unwrap();
        assert_eq!((numbers.delay.as_deref(), numbers.attempts.as_deref()), (Some("60"), Some("2")));
        let text = read(json!({"path": "/a", "delay": "60"})).unwrap();
        assert_eq!((text.delay.as_deref(), text.attempts), (Some("60"), None));
        assert!(read(json!({"path": "/a", "delay": [60]})).is_err());
    }
}
