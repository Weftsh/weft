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
    /// Every project of the team, by name: each app's `/etc/hosts` names them all, so a call to one its networks
    /// do not reach is answered with why rather than not found.
    pub projects: Vec<String>,
    pub networks: Vec<CallNetwork>,
    /// Every app of the projects in a network, wherever it runs.
    pub apps: Vec<InternalApp>,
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
    /// The name a call to it is served at, its route's host on the server it runs on; absent for a build of the
    /// production branch that production does not serve, which calls but is never called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}
