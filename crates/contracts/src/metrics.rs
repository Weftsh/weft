//! Metrics on the wire (decision 0054): what agents send each minute, and what `weft metrics` reads.

use serde::{Deserialize, Serialize};
use weft_domain::MinuteTotals;

use crate::bounded::{Batch, Name};

/// What one deployment did in one minute on the server sending it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMinute {
    pub project: Name,
    pub revision: Name,
    /// When the minute began, in milliseconds since the Unix epoch.
    pub minute: u64,
    pub totals: MinuteTotals,
}

/// The body of `POST /v1/agent/metrics`: the minutes that changed since the agent last sent them, the one in
/// progress included, each in place of what was sent for it before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricBatch {
    pub server: Name,
    pub minutes: Batch<AgentMinute>,
}

/// One minute of a project, summed across its deployments and servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MinuteView {
    /// When it began, in milliseconds since the Unix epoch.
    pub at: u64,
    #[serde(flatten)]
    #[schema(value_type = crate::schemas::MinuteTotalsShape)]
    pub totals: MinuteTotals,
}

/// What `metrics.get` answers: the minutes something was sent for, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MetricsView {
    pub minutes: Vec<MinuteView>,
    /// The fullest instance of the deployment production serves now; absent where nothing measured one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullest_production: Option<FullestView>,
    /// The fullest instance of the other deployments that are routed now; absent where nothing measured one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullest_previews: Option<FullestView>,
}

/// The instance nearest its own memory limit in the minutes read, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FullestView {
    /// The memory it used without its file cache, in megabytes.
    pub used_mb: u64,
    /// The memory it was held to, in megabytes.
    pub limit_mb: u64,
    /// When the minute it was read in began, in milliseconds since the Unix epoch: the newest of those as full.
    pub at: u64,
}

/// What the router counted for one app (`<project>/<revision>`) in one minute, in its load report: requests,
/// status classes, latency and bytes. What the app used of the server is the agent's to add.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouterMinute {
    pub app: String,
    /// When the minute began, in milliseconds since the Unix epoch.
    pub minute: u64,
    pub totals: MinuteTotals,
}
