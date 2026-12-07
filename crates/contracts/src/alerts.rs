//! Alerts by email on the wire (decision 0100).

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
