//! What a team is told of its apps and servers, by mail (`alerts`) and to an address of its own (`webhooks`): their names,
//! which the crate exports with the rest of its own (`lib.rs`).

pub use crate::alert_confirmations::{
    CONFIRMATION_COOLDOWN, CONFIRMATIONS_BY_TEAM, CONFIRMATIONS_KEPT, ConfirmationWait, ConfirmationsSent,
};
pub use crate::alert_fatigue::{
    ACME_TLS_GRACE, ALERT_BURST_WINDOW, ALERT_FLAP_COOLDOWN, ALERTS_PER_BURST, DEFAULT_DOWNTIME_ALERT_DELAY,
    DEPLOY_ALERT_GRACE, MAX_DOWNTIME_ALERT_DELAY, MIN_DOWNTIME_ALERT_DELAY, OFFLINE_ALERT_AFTER,
    PLANNED_MAINTENANCE_GRACE, burst_digest_entry, burst_digest_key, clamp_downtime_delay, coalesce_offline,
    coalesce_recovery, downtime_alert_due, flap_allows, in_acme_tls_grace, in_planned_maintenance,
    incident_project, incident_server, is_burst_digest, is_connection_incident, is_tls_issuance_failure,
    is_uptime_incident, offline_alert_due, offline_alert_prefix, server_incident_key, uptime_incident_key,
};
pub use crate::alert_settings::{ResolvedAlertPrefs, TeamAlertSettings, resolve_alert_prefs};
pub use crate::alerts::{
    ALERT_LEASE, ALERTS_PER_HOUR, Alert, AlertAddress, AlertEnd, CONFIRM_WITHIN, EmailAddress,
    EmailAddressError, GIVE_UP_AFTER, MOST_ALERT_ADDRESSES, Mail, alert_mail, confirmation_mail, retry_in,
};
pub use crate::webhook_events::{
    MOST_WEBHOOK_DELIVERIES_WAITING, MOST_WEBHOOKS, WEBHOOK_DELIVERIES_KEPT, WEBHOOK_GIVE_UP_AFTER,
    WEBHOOK_LEASE, WEBHOOK_POST_WITHIN, WebhookEventRefused, WebhookEventType, webhook_retry_after,
};
pub use crate::webhook_sign::{
    WEBHOOK_ID_HEADER, WEBHOOK_SIGNATURE_HEADER, WEBHOOK_TIMESTAMP_HEADER, msg_id_fits, signed_content,
    v1_signature_header,
};
pub use crate::webhook_url::{WebhookUrl, WebhookUrlError};
pub use crate::webhooks::{
    LEFT_OUT_TOLD_FOR, WebhookChange, WebhookDelivery, WebhookDeliveryEnd, WebhookDeliveryStatus,
    WebhookEndpoint, WebhookEndpointId, event_payload,
};
