//! Weft's GitHub App on the wire (decision 0045).

use serde::{Deserialize, Serialize};

/// A repository the team's installations of the App cover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GitHubRepository {
    /// `owner/name`.
    pub repo: String,
    pub private: bool,
    /// GitHub's default branch, when the App listing named one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
}

/// What `weft github repos` says: every repository Weft can read for the team, and where to install the App on
/// more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GitHubRepositories {
    pub install_url: String,
    pub repositories: Vec<GitHubRepository>,
}
