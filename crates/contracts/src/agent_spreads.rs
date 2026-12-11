//! What the control plane tells a server of a production spread across its team's servers (decision 0178): on a
//! server running it as a spread, each of its routes names the app's home; and on every server running a production
//! with a spread elsewhere, each of its routes names the app's other servers, so a router whose own replicas are not
//! up sends a visitor on, once, to one that runs the routed revision, and believes the visitor one of them sends on.

use serde::{Deserialize, Serialize};

/// Another of the team's servers running a route's production, where its router is, and the revisions its agent last
/// said run there (decision 0097).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteServer {
    pub id: String,
    /// The server's public address: a router sends on to the router there, over the channel between them where its
    /// table lists that server's key (decision 0167).
    pub address: core::net::IpAddr,
    /// Empty while its agent has said nothing fresh of the app, and for a spread starting or leaving, which is sent
    /// nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<String>,
}

impl RouteServer {
    /// Whether its agent last said `revision` runs there.
    pub fn runs(&self, revision: &str) -> bool {
        self.runs.iter().any(|runs| runs == revision)
    }
}
