//! Projects on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{Project, production_host};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateProject {
    pub name: String,
    /// `owner/name` on GitHub.
    pub repo: String,
    /// Where in the repository the project lives, such as `web/site`; the root when absent or empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
}

/// A change to a project's settings: each field given is changed, from the next deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateProject {
    /// Where in the repository the project lives; empty for the repository's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub repo: String,
    /// Where in the repository the project lives; absent for the repository's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_directory: Option<String>,
    /// Where production is served.
    pub url: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
}

impl ProjectView {
    pub fn of(project: &Project, platform_domain: &str) -> Self {
        Self {
            id: project.id.to_string(),
            name: project.name.to_string(),
            repo: project.repo.to_string(),
            root_directory: project.root.as_ref().map(ToString::to_string),
            url: format!("https://{}", production_host(&project.name, platform_domain)),
            created_at: project.created_at.as_millis(),
        }
    }
}

/// A server, as `weft servers list` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerView {
    pub id: String,
    pub agent_version: String,
    /// `online`, or `offline` when its agent has not called for a minute.
    pub status: String,
    pub first_seen: u64,
    pub last_seen: u64,
}
