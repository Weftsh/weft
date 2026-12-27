//! Reading all that `deployments.list` shows of one project besides its team's list of projects (decision 0265): in
//! Postgres in one statement, in memory store by store.

use weft_adapter_postgres::ProjectDeployments;
use weft_domain::{ProjectSlug, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeletedBranches, DeploymentStore, DiskWriteStore, ProjectStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadProjectDeployments: Sized {
    /// The deployments of `team`'s project called `name`, with what servers said of their apps since `words_since`, and
    /// what was measured of their disks since `writes_since`. Nothing where the team has no such project.
    fn project_deployments(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        words_since: Timestamp,
        writes_since: Timestamp,
    ) -> impl Future<Output = Result<ProjectDeployments, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadProjectDeployments for Postgres {
    async fn project_deployments(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        words_since: Timestamp,
        writes_since: Timestamp,
    ) -> Result<ProjectDeployments, String> {
        state.deployments.project_deployments(team, name, words_since, writes_since).await.map_err(said)
    }
}

impl ReadProjectDeployments for InMemory {
    async fn project_deployments(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
        words_since: Timestamp,
        writes_since: Timestamp,
    ) -> Result<ProjectDeployments, String> {
        let words = state.app_states.read(team, words_since).await.map_err(said)?;
        let Some(project) = state.projects.find(team, name).await.map_err(said)? else {
            return Ok(ProjectDeployments { words, ..ProjectDeployments::default() });
        };
        // A promote goes by these two.
        let (alias, revisions) = state.deployments.history(&project.id).await.map_err(said)?;
        Ok(ProjectDeployments {
            revisions,
            alias,
            writes: state.disk_writes.read(&project.id, writes_since.as_millis()).await.map_err(said)?,
            waiting: state.deployments.waiting_removals(&project.id).await.map_err(said)?,
            words,
        })
    }
}
