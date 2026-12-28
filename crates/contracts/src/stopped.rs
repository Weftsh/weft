//! A project its team stopped (#1828), as the control plane and its servers speak of it: the routing table names it with
//! the number of its stop, and a server answers with both once nothing of the project runs there any more. The number is
//! what tells a server's word about this stop from one about an earlier stop.

use serde::{Deserialize, Serialize};

use crate::bounded::Name;

/// A stopped project in a server's routing table (`RoutingTable::stopped`). It has no route there, so a server from
/// before this stops what it runs of it all the same, and says nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedProject {
    pub project: String,
    /// Which stop of the project this is: one more at each.
    pub number: u64,
    /// The hosts this server would serve for it if it ran. Empty for a private project, and on a server that would
    /// serve none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// The deployment that is to start the project, by its revision: the one build of it that may run meanwhile. Absent
    /// while no such deploy was asked for since the stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_with: Option<String>,
}

/// A server's word that nothing of a stopped project runs there any more (`AppsReport::stopped`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EndedProject {
    #[schema(value_type = String)]
    pub project: Name,
    /// The number of the stop, as the server's routing table gave it.
    pub number: u64,
}

#[cfg(test)]
#[path = "stopped_tests.rs"]
mod tests;
