//! Background jobs between the control plane and the agent of production's server (decision 0057): a claim of
//! due deliveries, held while there are none, and a report of how each went. Agent routes, not user operations.

use serde::{Deserialize, Serialize};
use weft_domain::OneLine;

use crate::bounded::Name;

/// The most deliveries one server makes at once; a claim asks for what it has room for.
pub const MOST_DELIVERING: usize = 8;

/// A claim of due deliveries for the apps whose production is placed on `server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryClaim {
    pub server: Name,
    /// How many it may be handed, at most `MOST_DELIVERING`.
    pub most: usize,
    /// How long the control plane may hold the claim while none is due, at most `MAX_HOLD_SECONDS`; absent, it is
    /// answered at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_seconds: Option<u64>,
}

/// One delivery to make: a POST of `payload` to `path` on `host`, through the router on the server, with the app's
/// own key, before `lease_seconds` run out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedDelivery {
    pub job: String,
    pub project: String,
    pub host: String,
    pub path: String,
    pub payload: String,
    /// Which attempt this is, from 1: what the report names.
    pub attempt: u32,
    /// The app's own key (`WEFT_TOKEN`), which the request carries so the app knows it is Weft's.
    pub key: String,
    pub lease_seconds: u64,
}

/// Neither the app's key nor what the job carries, which is the app's own.
impl std::fmt::Debug for AssignedDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssignedDelivery")
            .field("job", &self.job)
            .field("project", &self.project)
            .field("host", &self.host)
            .field("path", &self.path)
            .field("attempt", &self.attempt)
            .field("lease_seconds", &self.lease_seconds)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deliveries {
    pub deliveries: Vec<AssignedDelivery>,
}

/// How one delivery went: the app's answer, or why none came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryReport {
    pub server: Name,
    pub attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<OneLine<500>>,
}
