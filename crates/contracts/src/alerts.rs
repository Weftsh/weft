//! Alerts by email on the wire (decisions 0100, 0197).

use serde::{Deserialize, Serialize};

/// One address of `weft alerts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlertAddressView {
    pub address: String,
    /// When it was named, in milliseconds since the epoch.
    pub added_at: u64,
    /// When someone confirmed it from the link mailed to it; absent while it waits, and gets nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed_at: Option<u64>,
}

/// The body of `weft alerts add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddAlertAddress {
    pub address: String,
}

/// What `weft alerts add` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlertAddressAdded {
    /// The address as kept: trimmed, in lower case.
    pub address: String,
    /// `true` when it was confirmed already, and nothing was mailed; `false` when a link to confirm it was mailed.
    pub confirmed: bool,
}

/// What `weft alerts remove` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlertAddressRemoved {
    pub address: String,
    /// Whether the team named it.
    pub removed: bool,
}

/// Team defaults for production uptime mail (decision 0197): `weft alerts settings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlertSettingsView {
    /// Continuous downtime before a production-down mail, in seconds (default 300).
    pub downtime_alert_delay_seconds: u64,
    /// Whether deploys and promotions pause uptime mail (default true).
    pub pause_alerts_during_deploy: bool,
}

/// Body of `weft alerts settings` (PUT): each field optional; omitted leaves the current value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct UpdateAlertSettings {
    /// Continuous downtime before a production-down mail, in seconds (60–3600), as digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downtime_alert_delay_seconds: Option<String>,
    /// Whether deploys pause uptime mail: `on` or `off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_alerts_during_deploy: Option<String>,
}
