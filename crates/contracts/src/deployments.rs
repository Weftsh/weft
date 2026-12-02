//! Deployments on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{BranchLabel, Project, Revision, RevisionStatus, preview_host, production_host};

/// What to deploy. Without a branch, the production branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartDeploy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Building,
    Ready,
    Failed,
}

impl From<RevisionStatus> for DeploymentStatus {
    fn from(status: RevisionStatus) -> Self {
        match status {
            RevisionStatus::Building => Self::Building,
            RevisionStatus::Ready => Self::Ready,
            RevisionStatus::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentView {
    pub id: String,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub status: DeploymentStatus,
    /// Why the build failed, when it did: the command, how it ended, the end of its output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What its configuration asked for that Weft did not do, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Whether production serves this deployment now.
    pub production: bool,
    /// The branch's preview URL; production's URL when `production` is true.
    pub url: String,
    pub created_at: u64,
}

/// The domains URLs are built on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domains {
    pub platform: String,
    pub previews: String,
}

impl DeploymentView {
    pub fn of(project: &Project, revision: &Revision, production: bool, domains: &Domains) -> Self {
        let host = if production {
            production_host(&project.name, &domains.platform)
        } else {
            preview_host(&BranchLabel::from_branch(&revision.branch), &project.name, &domains.previews)
        };
        Self {
            id: revision.id.to_string(),
            branch: revision.branch.clone(),
            commit: revision.commit.clone(),
            status: revision.status.into(),
            error: revision.failure.clone(),
            warnings: revision.warnings.clone(),
            production,
            url: format!("https://{host}"),
            created_at: revision.created_at.as_millis(),
        }
    }
}
