//! Edge mode on the wire (decision 0086).

use serde::{Deserialize, Serialize};

/// `edge.enable`'s input: the connected account whose servers hold the address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnableEdge {
    pub cloud: String,
}

/// A team's edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeView {
    /// The account it is in: `digitalocean`, `hetzner` or `vultr`.
    pub cloud: String,
    /// The address every app of the team answers at.
    pub address: String,
    /// The server it is routed to; absent while no server of the account can hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The server that takes it when the holder stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standby: Option<String>,
    /// When it was turned on, in milliseconds since the epoch.
    pub since: u64,
    /// When it was turned off, if it was: names point at their servers again from then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<u64>,
    /// When the address is given back to the provider, once it was turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_back_at: Option<u64>,
}

/// `edge.show`'s answer: the team's edge, absent while edge mode is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeShown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<EdgeView>,
}
