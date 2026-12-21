//! A team's private networks (decision 0167): which of its projects may call each other at
//! `http://<project>.internal`, and nothing else may.

use serde::{Deserialize, Serialize};

/// A network, as shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NetworkView {
    pub name: String,
    /// The projects it holds, by name, in order; each reaches every other at `http://<project>.internal`.
    pub projects: Vec<String>,
    /// Whether a preview with no partner of its own branch reaches the other project's production.
    pub previews_reach_production: bool,
}

/// A network to make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateNetwork {
    pub name: String,
}

/// A project to put in a network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddToNetwork {
    pub project: String,
}

/// `on` or `off`: whether a preview whose branch another project lacks calls that project's production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewsReachProduction {
    pub state: String,
}

/// What `networks.delete` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NetworkDeleted {
    pub network: String,
    /// Whether the team had it.
    pub deleted: bool,
}
