//! What agents and the control plane say to each other (`docs/decisions/0003-agent-transport.md`). These are
//! not user operations, so they are not in `OPERATIONS`; `AGENT_ROUTES` lists them for the routing test.

use serde::{Deserialize, Serialize};
use weft_domain::{Job, JobKind};

use crate::operations::Method;

/// Every route an agent calls: (method, path).
pub const AGENT_ROUTES: &[(Method, &str)] = &[
    (Method::Post, "/v1/agent/claim"),
    (Method::Post, "/v1/agent/jobs/{id}/renew"),
    (Method::Post, "/v1/agent/jobs/{id}/report"),
];

/// Who is calling: the server the agent runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHello {
    pub server: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub server: String,
    pub succeeded: bool,
    /// Why it failed, in a line a person can act on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    Build {
        project: String,
        revision: String,
        /// `owner/name` on GitHub.
        repo: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
    },
}

/// A job handed to an agent. Renew well inside `lease_seconds`, or another server may take it over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedJob {
    pub id: String,
    pub work: Work,
    pub lease_seconds: u64,
}

impl AssignedJob {
    pub fn of(job: &Job, lease_seconds: u64) -> Self {
        let work = match &job.kind {
            JobKind::Build { project, revision, repo, branch, commit } => Work::Build {
                project: project.to_string(),
                revision: revision.to_string(),
                repo: repo.to_string(),
                branch: branch.clone(),
                commit: commit.clone(),
            },
        };
        Self { id: job.id.to_string(), work, lease_seconds }
    }
}

/// The answer to a claim: a job, or nothing to do yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<AssignedJob>,
}
