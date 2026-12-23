//! Edge mode on the wire (decision 0086).

use serde::{Deserialize, Serialize};

/// `edge.enable`'s input: the connected account whose servers hold the address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EnableEdge {
    pub cloud: String,
}

/// A team's edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EdgeView {
    /// The account it is in: `digitalocean`, `hetzner` or `vultr`.
    pub cloud: String,
    /// The address every app of the team answers at.
    pub address: String,
    /// The server it is routed to; absent while no server of the account can hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The server that takes it when the holder stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standby: Option<String>,
    /// When it was turned on, in milliseconds since the epoch.
    pub since: u64,
    /// When it was turned off, if it was: names point at their servers again from the next pass over them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<u64>,
    /// When the address is given back to the provider, once it was turned off and no name leads there: absent until the
    /// last of Weft's names has left it, which its DNS provider being out of reach puts off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_back_at: Option<u64>,
    /// `edge.disable`'s: each custom domain that may be pointed at the address by an A record made by hand, with the
    /// record it needs now. The provider gives the address to another customer once it is given back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<crate::DomainView>,
}

/// `edge.show`'s answer: the team's edge, absent while edge mode is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EdgeShown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<EdgeView>,
}

/// The asking server's part in its team's edge (decision 0086), in its routing table while it may come to hold the edge
/// address, so that it can pass on every app before the address reaches it, and while the edge names it as holder or
/// standby; until the address is given back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeRole {
    /// The edge address: the agent lists it in `<data>/edge/addresses`, for the server's root unit to add.
    pub address: core::net::IpAddr,
    /// The team's hosts whose apps run on other servers: the router passes their connections on, each to the server
    /// that runs it; and those of a production spread across servers (decision 0178), to each of them in turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<EdgePass>,
}

/// Where a team's edge address is (decision 0210), in the routing table of each of its servers: an order for a name at
/// the address that was refused while it led to another server is asked for again by it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeAt {
    /// The edge address.
    pub address: core::net::IpAddr,
    /// The id of the server the provider was last read to have it at; absent while it is being moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

/// A host an edge server passes on, and the address of the server that runs its app: for a production spread across
/// the team's servers (decision 0178), each server serving it takes its turn, this one too where it serves it. Only
/// an edge server whose agent takes spreads is given more than `to`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EdgePass {
    pub host: String,
    pub to: core::net::IpAddr,
    /// The other servers serving the app, each taking its turn after `to`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<core::net::IpAddr>,
    /// Whether this server serves the app too, and answers its own turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub here: bool,
}

impl EdgePass {
    /// `host` passed on to the one server at `to` that runs its app.
    pub fn to(host: impl Into<String>, to: core::net::IpAddr) -> Self {
        Self { host: host.into(), to, also: Vec::new(), here: false }
    }
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
