//! Product analytics (PRD: "PostHog event for every new user action"; the funnel visit → CTA click → GitHub
//! sign-in → server connected → first live URL; decision 0028): what is sent, and nothing that names a
//! person. Events go by team, which is the funnel's unit.

use std::collections::BTreeMap;

use crate::time::Timestamp;

/// One event, as an analytics service takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    /// An operation's id (`projects.create`), or a funnel step (`signed_in`, `server_connected`, `live_url`).
    pub event: String,
    /// Whose it is: the team, never a person's name or login.
    pub distinct_id: String,
    pub properties: BTreeMap<String, String>,
    /// What is sent as numbers, beside `properties`: how long an operation took.
    pub numbers: BTreeMap<String, u64>,
    pub at: Timestamp,
}

/// The funnel steps the control plane sees, after the site's visit and CTA click.
pub mod funnel {
    pub const SIGNED_IN: &str = "signed_in";
    pub const SERVER_CONNECTED: &str = "server_connected";
    pub const LIVE_URL: &str = "live_url";
}

/// Telemetry events (decision 0172): `tracing` events logged with this module's target, and sent to product
/// analytics where the control plane has them, under the team of the project they name.
pub mod telemetry {
    /// The target a telemetry event is logged with.
    pub const TARGET: &str = "weft::telemetry";
    /// A job in Weft's queue ended: its report was taken, or its last lease ran out.
    pub const JOB_FINISHED: &str = "job.finished";
}

/// The attribution a sign-in link carries from the site (its first-touch UTM parameters and referrer), and
/// the visitor's anonymous id there, kept through sign-up. Anything else on the link is dropped.
pub const ATTRIBUTION: [&str; 7] =
    ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "ref", "visitor"];
