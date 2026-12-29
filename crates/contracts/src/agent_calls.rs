//! Calls inside a team's private networks, as each server's routing table carries them (decision 0167): the team's
//! networks and every app of the projects they hold, from which a router works out, by `weft_domain::network::reach`,
//! whether the app that calls `http://<project>.internal` reaches it and which of its apps answers; and the routes of
//! private projects, which answer such calls and no visitor. Listed once each, not by caller and target, so a table
//! grows with a team's apps and not with their square.

use serde::{Deserialize, Serialize};

use crate::RouteEnvironment;

/// What a server needs to serve calls inside its team's networks; absent while the team has none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calls {
    /// The team's id, which a caller's claims name it by.
    #[serde(default)]
    pub team: String,
    /// Every project of the team: each app's `/etc/hosts` names them all, so a call to one its networks do not
    /// reach is answered with why rather than not found.
    pub projects: Vec<CallProject>,
    pub networks: Vec<CallNetwork>,
    /// Every app of the projects in a network, wherever it runs.
    pub apps: Vec<InternalApp>,
    /// The team's servers those apps run on or may call from (`InternalApp::also_on`), each with the address a call
    /// from another server reaches its router at and the key that router must prove itself with; a server whose agent
    /// has said neither is left out, and a call from another server reaches none of its apps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<CallServer>,
}

/// One of the team's servers, as a router on another carries a call to it (decision 0167).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallServer {
    pub id: String,
    pub address: core::net::IpAddr,
    /// The public half of its router's key, `ed25519:<hex>`: the certificate it answers with must hold it.
    pub router_key: String,
}

/// One of the team's servers that forwards visitors here (decision 0167): believed by who it is and the key it proves
/// that with, never by an address alone, which a server says itself and could say of another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardingServer {
    pub id: String,
    /// Where it is, which an edge server's connections come from; absent when it has not said, or another of the team's
    /// servers is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<core::net::IpAddr>,
    /// The public half of its router's key (`ed25519:<hex>`); absent for an agent from before keys, which is believed
    /// by its address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_key: Option<String>,
}

/// The file in the server's data directory its router's key is kept in, beside the identity key: made by whichever of
/// the agent and the router needs it first, never shown to an app (decision 0167).
pub const ROUTER_KEY_FILE: &str = "router-key";

/// One of the team's projects, as a call names it and as its networks hold it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallProject {
    pub id: String,
    pub name: String,
}

/// One of the team's networks: the projects it holds, by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallNetwork {
    pub name: String,
    pub projects: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub previews_reach_production: bool,
}

/// An app inside a network: one process, a project's revision as it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InternalApp {
    /// The project's id.
    pub project: String,
    /// The project's name, as `<name>.internal` names it and a caller's claims say it.
    pub name: String,
    pub revision: String,
    /// Production's process, or a preview's: which deployment it calls as.
    pub environment: RouteEnvironment,
    /// A preview's git branch, as it was pushed: what its calls pair by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The team's server it runs on; absent while it is placed on none, when the server asking runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The other servers it may call from, each believed about it as `server` is: those its production spreads to
    /// (decision 0178), and both ends of a move of it until that is over (`specs/tla/SpreadCallers.tla`). A router from
    /// before this reads past it, and believes `server` alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<String>,
    /// The name a call to it is served at, its route's host on the server it runs on; absent for a build of the
    /// production branch that production does not serve, which calls but is never called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// The file in the router's data directory where the agent lists the caller ports it wants listened on.
pub const CALLERS_FILE: &str = "callers.json";

/// The file the router writes back once it listens on each port it lists, for the agent to wait on before it forwards
/// an app's calls there (`specs/tla/CallerPorts.tla`: a port is forwarded only once its listener is the app's).
pub const CALLERS_HELD_FILE: &str = "callers-held.json";

/// The ports on the server's loopback, one per app in a network, that its calls to `<project>.internal` reach the
/// router on; the port is how the router knows which app called, since nothing an app sends can say so.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallerPorts {
    pub ports: Vec<CallerPort>,
    /// The ports apps reach their services on (decision 2051). Apart from `ports`: a router from before them reads past
    /// this list, and so never says that it holds one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceCallerPort>,
}

/// One app's caller port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallerPort {
    pub port: u16,
    /// The revision whose processes call through it.
    pub revision: String,
}

/// The port one app reaches one service on: it says which app asks, and for which service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceCallerPort {
    pub port: u16,
    /// The service's id.
    pub service: String,
    pub project: String,
    pub environment: RouteEnvironment,
    pub revision: String,
}

#[cfg(test)]
#[path = "agent_calls_tests.rs"]
mod tests;
