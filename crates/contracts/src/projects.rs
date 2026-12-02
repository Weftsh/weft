//! Projects on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{Project, production_host};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateProject {
    pub name: String,
    /// `owner/name` on GitHub.
    pub repo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub repo: String,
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
            url: format!("https://{}", production_host(&project.name, platform_domain)),
            created_at: project.created_at.as_millis(),
        }
    }
}
