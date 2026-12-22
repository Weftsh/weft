//! The agent rollout on the wire (decision 0069): what a claim is told beside its job, and the operator's view.

use serde::{Deserialize, Serialize};

/// What a server is told to do with its agent, in the answer to a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Update {
    /// Take this release: fetch it from `releases`, check it against Weft's key, and move to it.
    Take { version: String, releases: String },
    /// Go back to the version it ran before.
    GoBack,
    /// Something this release does not know, from a newer control plane: said in the agent's log, and not done.
    #[serde(other)]
    Unknown,
}

/// `agents.rollout` and `agents.halt`: the release the control plane names, and its rollout once one started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RolloutView {
    /// The release servers are moved to (`WEFT_RELEASE_VERSION`).
    pub release: String,
    /// `canary`, `early` or `all`; none before any server has been moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// Whether no server takes it any more and those that did go back.
    #[serde(default)]
    pub halted: bool,
    /// Why it halted: the kill switch, or what the first unhealthy server said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub halted_because: Option<String>,
    /// When it started, in seconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// Why the stage does not move on yet, if it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    /// How many servers the rollout moves, those that took it included.
    pub moving: usize,
    /// The teams it is held back from, as one of a team's servers took it and was unhealthy: that team's servers go
    /// back, and no other's do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held_back: Vec<String>,
    /// Each server that took the release.
    #[serde(default)]
    pub took: Vec<TookView>,
    /// Servers on another version whose agents cannot take a release themselves: installed again, they move.
    #[serde(default)]
    pub cannot_update: Vec<StuckView>,
    /// Servers whose router serves by another release than their agent runs, and has for longer than a server is given
    /// to move: what the release fixes in the router is not fixed there (decision 0115).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routers_apart: Vec<RouterApartView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TookView {
    pub server: String,
    /// The team it is (a control plane before this one does not say).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// The version it ran before, and goes back to.
    pub previous: String,
    /// When it took it, in seconds since the epoch.
    pub at: u64,
    /// `healthy` or `unhealthy`; or `unfetched`, where it could not get the release and asks again by itself. None
    /// until it says one of these or is counted as unhealthy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StuckView {
    pub server: String,
    pub team: String,
    pub version: String,
}

/// A server whose router did not move to its agent's release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RouterApartView {
    pub server: String,
    pub team: String,
    /// The release its agent runs.
    pub agent: String,
    /// The release its router serves by.
    pub router: String,
}
