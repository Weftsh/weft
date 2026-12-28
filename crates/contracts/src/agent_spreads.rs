//! What the control plane tells a server of a production spread across its team's servers (decision 0178): on a
//! server running it as a spread, each of its routes names the app's home; and on every server running a production
//! with a spread elsewhere, each of its routes names the app's other servers, so a router whose own replicas are not
//! up sends a visitor on, once, to one that runs the routed revision, and believes the visitor one of them sends on.

use core::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::{HostRoute, RouteMove, RoutingTable, StoppedChallenges};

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

impl RoutingTable {
    /// The servers that pass an authority's challenge for `route`'s host on to this one, so a host that DNS leads to
    /// one of them gets its certificate here (decision 0210): the one its app has just moved here from (decision 0071),
    /// and the others running its production (decision 0178). `forwarders` names servers and no hosts, so for any other
    /// route it says only that one of them may.
    pub fn challenges_passed_by(&self, route: &HostRoute) -> impl Iterator<Item = IpAddr> {
        self.left_for(route.moving.as_ref()).chain(route.servers.iter().map(|server| server.address))
    }

    /// The same for the hosts of a stopped app: a moved one's names still lead where they did, and a spread's only until
    /// the spread, which the control plane ends, has left.
    pub fn stopped_challenges_passed_by(&self, of: &StoppedChallenges) -> impl Iterator<Item = IpAddr> {
        self.left_for(of.moving.as_ref()).chain(of.servers.iter().copied())
    }

    /// Those that may be the server an app left for this one, whose part in its move is `moving`.
    fn left_for(&self, moving: Option<&RouteMove>) -> impl Iterator<Item = IpAddr> {
        let arrived = matches!(moving, Some(RouteMove::Arrived { .. }));
        self.forwarders.iter().copied().filter(move |_| arrived)
    }
}
