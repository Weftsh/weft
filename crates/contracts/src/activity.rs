//! The activity log on the wire (decision 0025).

use serde::{Deserialize, Serialize};

/// One entry of `weft activity`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ActivityView {
    /// When, in milliseconds since the epoch.
    pub at: u64,
    /// Who acted: `autoscaler`, or `weft` for what uptime checks found.
    pub by: String,
    pub what: String,
    pub why: String,
    /// Whether it was done; `false` for what a dry run would have done, or what was held back.
    pub done: bool,
}
