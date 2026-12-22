//! Who may open a project's previews, and its production when protected (decision 0019).

use serde::{Deserialize, Serialize};

/// A project's policy, as shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AccessView {
    pub project: String,
    /// Who it lets in, as people name them: `team-members`, `org:acme`, `team:acme/design`, `user:octocat`.
    pub allowed: Vec<String>,
    /// Whether production asks for sign-in too.
    pub protect_production: bool,
    /// Whether it has no public address: no visitor reaches it, only the projects in a network with it (decision 0167).
    #[serde(default)]
    pub private: bool,
}

/// Someone to let in or keep out, as people name them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeAccess {
    pub who: String,
}

/// `on` or `off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProtectProduction {
    pub protect: String,
}

/// `on` or `off`: whether a project has no public address, reached only by the projects in a network with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPrivate {
    pub private: String,
}

/// A project's policy as routers get it, by project id; projects with the default policy are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProjectAccess {
    pub project: String,
    pub allowed: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protect_production: bool,
    /// The ids of the project's share links that were revoked, until a day after each runs out (decision 0186).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revoked_links: Vec<String>,
}
