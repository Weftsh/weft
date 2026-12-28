//! Outbound Standard Webhooks on the wire (decision 0209). A signing secret is only in
//! [`WebhookCreated`] and [`WebhookSecretRotated`].
//!
//! `events` is a JSON array from the CLI and a comma-separated string from MCP, which sends every input as a
//! string. Both decode to the same list.

use std::fmt;

use serde::de::Deserializer;
use serde::{Deserialize, Serialize};

/// One subscription, with no signing secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookView {
    pub id: String,
    pub url: String,
    pub events: Vec<String>,
    pub enabled: bool,
    pub created_at: u64,
    pub updated_at: u64,
    /// When the last event was left out because 1,000 deliveries waited for this webhook already. Absent when none was in
    /// the last 7 days. `webhooks.deliveries` says why they wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_at: Option<u64>,
}

/// A subscription just created. `secret` is the plaintext `whsec_…`, shown only in this answer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookCreated {
    pub id: String,
    pub url: String,
    pub events: Vec<String>,
    pub enabled: bool,
    pub created_at: u64,
    pub updated_at: u64,
    pub secret: String,
}

impl fmt::Debug for WebhookCreated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookCreated").field("id", &self.id).field("url", &self.url).finish_non_exhaustive()
    }
}

/// A signing secret just replaced. The previous secret stops working.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookSecretRotated {
    pub id: String,
    pub secret: String,
}

impl fmt::Debug for WebhookSecretRotated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookSecretRotated").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A subscription removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookDeleted {
    pub id: String,
    pub deleted: bool,
}

/// One queued or finished delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookDeliveryView {
    pub id: i64,
    pub event: String,
    pub msg_id: String,
    /// `pending`, `delivering`, `succeeded`, `failed` or `gave_up`.
    pub status: String,
    pub tries: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_status_code: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<u64>,
    pub due: u64,
}

/// A test delivery just queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookTested {
    pub id: String,
    pub delivery: i64,
    pub event: String,
}

/// Name a subscription. `events` is a list, or one string of names separated by commas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWebhook {
    pub url: String,
    #[serde(deserialize_with = "comma_or_list")]
    pub events: Vec<String>,
}

/// Change a subscription. A field left out stays as it is. `enabled` is `on` or `off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct UpdateWebhook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "comma_or_list_option")]
    pub events: Option<Vec<String>>,
    /// `on` or `off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<String>,
}

/// Queue one event. Left out, it is the first the webhook asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct TestWebhook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum EventsInput {
    List(Vec<String>),
    Text(String),
}

fn split_events(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

fn comma_or_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Ok(match EventsInput::deserialize(deserializer)? {
        EventsInput::List(events) => events,
        EventsInput::Text(text) => split_events(&text),
    })
}

fn comma_or_list_option<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    comma_or_list(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_arrive_as_a_list_or_a_comma_separated_string() {
        let list: CreateWebhook = serde_json::from_str(
            r#"{"url":"https://hooks.example.com/weft","events":["deploy.succeeded","deploy.failed"]}"#,
        )
        .unwrap();
        assert_eq!(list.events, ["deploy.succeeded", "deploy.failed"]);
        let text: CreateWebhook = serde_json::from_str(
            r#"{"url":"https://hooks.example.com/weft","events":"deploy.succeeded, server.offline"}"#,
        )
        .unwrap();
        assert_eq!(text.events, ["deploy.succeeded", "server.offline"]);
        let update: UpdateWebhook = serde_json::from_str(r#"{"enabled":"off"}"#).unwrap();
        assert_eq!(update.events, None);
        assert_eq!(update.enabled.as_deref(), Some("off"));
    }

    /// `{"enable": "off"}` was answered 200 with nothing changed, so whoever sent it took the webhook for off.
    #[test]
    fn a_field_that_is_not_one_is_refused_rather_than_ignored() {
        let url = "https://hooks.example.com/weft";
        let create = format!(r#"{{"url":"{url}","events":["deploy.failed"],"enabled":"off"}}"#);
        assert!(serde_json::from_str::<CreateWebhook>(&create).is_err());
        assert!(serde_json::from_str::<UpdateWebhook>(r#"{"enable":"off"}"#).is_err());
        assert!(serde_json::from_str::<TestWebhook>(r#"{"events":"deploy.failed"}"#).is_err());
        assert_eq!(serde_json::from_str::<TestWebhook>("{}").unwrap(), TestWebhook::default());
    }

    #[test]
    fn a_secret_just_shown_is_in_the_answer_and_in_no_debug_output() {
        let secret = "whsec_c2hvd24gb25jZQ==".to_owned();
        let rotated = WebhookSecretRotated { id: "whook_1".to_owned(), secret: secret.clone() };
        let created = WebhookCreated {
            id: "whook_1".to_owned(),
            url: "https://hooks.example.com/weft".to_owned(),
            events: vec![],
            enabled: true,
            created_at: 1,
            updated_at: 1,
            secret: secret.clone(),
        };
        assert!(serde_json::to_string(&created).unwrap().contains(&secret));
        let shown = format!("{created:?} {rotated:?}");
        assert!(shown.contains("whook_1") && !shown.contains("whsec_"), "{shown}");
    }

    #[test]
    fn a_view_has_no_secret_field() {
        let view = WebhookView {
            id: "whook_1".to_owned(),
            url: "https://hooks.example.com/weft".to_owned(),
            events: vec!["deploy.succeeded".to_owned()],
            enabled: true,
            created_at: 1,
            updated_at: 1,
            left_out_at: None,
        };
        let json = serde_json::to_string(&view).unwrap_or_default();
        assert!(!json.contains("secret"));
        assert!(!json.contains("whsec_"));
    }
}
