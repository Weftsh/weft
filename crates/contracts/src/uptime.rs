//! Uptime on the wire (decision 0055): what `weft uptime` and the MCP tool `get_uptime` read.

use serde::{Deserialize, Serialize};

/// What `uptime.get` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UptimeView {
    /// Where production is checked; none while the project has no production, or is private, and nothing checks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The project is private (decision 0167): it has no public address, so nothing checks it from outside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// `up` or `down`; none before the first check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Since when production has been up or down, in milliseconds since the Unix epoch: the first check of all,
    /// the check that found it up again, or the first of the failed checks that made it down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// How many of the last 24 hours' checks found production up.
    pub answered: u64,
    /// How many checks were made in the last 24 hours.
    pub checked: u64,
    /// The newest checks, oldest first: the last hour's at most.
    pub checks: Vec<CheckView>,
    /// The outages of the last 30 days, oldest first; the last may still be going on.
    pub outages: Vec<OutageView>,
}

/// One check of production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CheckView {
    /// When it was made, in milliseconds since the Unix epoch.
    pub at: u64,
    /// Whether it found production up: an answer under 500.
    pub up: bool,
    /// The answer's status; none if no answer came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Why no answer came: none in time, a refused connection, a name that does not resolve, a TLS failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How long the answer's head took, or how long it waited for none, in milliseconds.
    pub took_ms: u64,
}

/// A time production was down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OutageView {
    /// The first of the failed checks that made it down, in milliseconds since the Unix epoch.
    pub started: u64,
    /// The check that found it up again; none while it lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<u64>,
    /// What the check that made it down found: a status, or why no answer came.
    pub reason: String,
}
