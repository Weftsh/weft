//! Outbound webhook subscriptions and their delivery outbox (decision 0209).

use core::fmt;
use core::time::Duration;

use crate::ids::{InvalidId, TeamId};
use crate::time::Timestamp;
use crate::webhook_events::WebhookEventType;
use crate::webhook_url::WebhookUrl;

/// One team's webhook subscription (`whook_…` from the Ids port).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WebhookEndpointId(String);

impl WebhookEndpointId {
    pub fn parse(value: &str) -> Result<Self, InvalidId> {
        if is_id(value) { Ok(Self(value.to_owned())) } else { Err(InvalidId(value.to_owned())) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WebhookEndpointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// How long a webhook tells of an event that was left out.
pub const LEFT_OUT_TOLD_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A team's webhook subscription: URL, events, enable flag, and sealed signing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookEndpoint {
    pub id: WebhookEndpointId,
    pub team: TeamId,
    pub url: WebhookUrl,
    pub events: Vec<WebhookEventType>,
    pub enabled: bool,
    /// Sealed `whsec_…` bytes; never shown after create/rotate.
    pub sealed_secret: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// When the last event was not queued for it because too many deliveries waited already, however long ago:
    /// `left_out` is what a person is told.
    pub left_out_at: Option<Timestamp>,
}

impl WebhookEndpoint {
    pub fn listens_for(&self, event: WebhookEventType) -> bool {
        self.enabled && self.events.contains(&event)
    }

    /// When an event was last left out, for as long as a team is told of it: `LEFT_OUT_TOLD_FOR`.
    pub fn left_out(&self, now: Timestamp) -> Option<Timestamp> {
        self.left_out_at.filter(|at| now.since(*at) <= LEFT_OUT_TOLD_FOR)
    }
}

/// What a change leaves of an endpoint and what it does not: a field left `None` stays as it is, whoever changed it last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebhookChange {
    pub url: Option<WebhookUrl>,
    pub events: Option<Vec<WebhookEventType>>,
    pub enabled: Option<bool>,
}

/// How a delivery claim ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookDeliveryEnd {
    /// POSTed with a 2xx.
    Sent { at: Timestamp, status_code: u16 },
    /// Try again at `due`.
    Retry { due: Timestamp, status_code: Option<u16>, error: String },
    /// Past give-up, or the endpoint was removed.
    GaveUp { error: String },
}

/// Standing of a delivery row for inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookDeliveryStatus {
    Pending,
    Delivering,
    Succeeded,
    Failed,
    GaveUp,
}

impl WebhookDeliveryStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivering => "delivering",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::GaveUp => "gave_up",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "pending" => Self::Pending,
            "delivering" => Self::Delivering,
            "succeeded" => Self::Succeeded,
            "failed" => Self::Failed,
            "gave_up" => Self::GaveUp,
            _ => return None,
        })
    }
}

impl fmt::Display for WebhookDeliveryStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One outbound delivery, claimed under a lease like alert mails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDelivery {
    pub id: i64,
    pub endpoint_id: WebhookEndpointId,
    pub team: TeamId,
    pub event: WebhookEventType,
    /// Standard Webhooks message id (`msg_…`), stable across retries.
    pub msg_id: String,
    pub payload: String,
    pub status: WebhookDeliveryStatus,
    pub tries: u32,
    pub due: Timestamp,
    pub last_status_code: Option<u16>,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub delivered_at: Option<Timestamp>,
}

/// Thin JSON body for a lifecycle event (Standard Webhooks payload recommendations).
/// `data_json` is a JSON object already serialised (no surrounding spaces required).
pub fn event_payload(event: WebhookEventType, at: Timestamp, data_json: &str) -> String {
    format!("{{\"type\":\"{}\",\"timestamp\":\"{}\",\"data\":{}}}", event.as_str(), at.iso8601(), data_json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webhook_events::WebhookEventType;

    #[test]
    fn payload_is_minified_json_with_iso_timestamp() {
        let at = Timestamp::from_millis(1_670_000_000_000);
        let body = event_payload(WebhookEventType::DeploySucceeded, at, r#"{"project":"shop"}"#);
        assert!(body.starts_with(r#"{"type":"deploy.succeeded","timestamp":"#));
        assert!(body.ends_with(r#","data":{"project":"shop"}}"#));
        assert!(!body.contains(' '));
    }

    fn endpoint(enabled: bool, left_out_at: Option<Timestamp>) -> WebhookEndpoint {
        WebhookEndpoint {
            id: WebhookEndpointId::parse("whook_1").unwrap(),
            team: TeamId::parse("team_a").unwrap(),
            url: WebhookUrl::parse("https://hooks.example.com/x").unwrap(),
            events: vec![WebhookEventType::DeployFailed],
            enabled,
            sealed_secret: vec![],
            created_at: Timestamp::from_millis(1),
            updated_at: Timestamp::from_millis(1),
            left_out_at,
        }
    }

    #[test]
    fn disabled_endpoints_listen_for_nothing() {
        assert!(!endpoint(false, None).listens_for(WebhookEventType::DeployFailed));
    }

    #[test]
    fn an_event_left_out_is_told_of_for_seven_days() {
        let at = Timestamp::from_millis(1_670_000_000_000);
        let hook = endpoint(true, Some(at));
        let last = at.plus(LEFT_OUT_TOLD_FOR);
        assert_eq!([at, last].map(|now| hook.left_out(now)), [Some(at); 2]);
        assert_eq!(hook.left_out(last.plus(Duration::from_millis(1))), None);
        assert_eq!(
            hook.left_out(at.minus(Duration::from_secs(1))),
            Some(at),
            "told by a clock a little ahead"
        );
        assert_eq!(endpoint(true, None).left_out(at), None);
    }
}
