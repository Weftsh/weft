//! The activity log (PRD: "Every scaling action and its reason is in the activity log and audit trail"):
//! what the platform did on its own, or would have done, and why.

use crate::ids::TeamId;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The team whose log it is in (decision 0041).
    pub team: TeamId,
    pub at: Timestamp,
    /// Who acted: `autoscaler`.
    pub by: String,
    /// What was done, or would have been: `added srv_x in hetzner`.
    pub what: String,
    /// Why, with the figures that decided it.
    pub why: String,
    /// Whether it was done; `false` for what a dry run would have done, or what was held back.
    pub done: bool,
}
