//! Reading what a server is told with a build beside its variables (decision 0265): in Postgres in one statement, in
//! memory store by store.

use weft_adapter_postgres::JobDetails;
use weft_domain::{ProjectId, RevisionId, TeamId};
use weft_ports::{
    DeploymentStore, DomainStore, FigureStore, MoveStore, ServerStore, SpreadStore, UploadStore,
};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadJobDetails: Sized {
    /// What the stores hold of the build of `its` deployment, one of `team`'s, and what each of the team's `projects`
    /// routes. Asked once the build is claimed, since the claim may place its app.
    fn job_details(
        state: &AppState<Self>,
        team: &TeamId,
        its: (&ProjectId, &RevisionId),
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<JobDetails, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadJobDetails for Postgres {
    async fn job_details(
        state: &AppState<Self>,
        team: &TeamId,
        its: (&ProjectId, &RevisionId),
        projects: &[ProjectId],
    ) -> Result<JobDetails, String> {
        state.deployments.job_details(team, its, projects).await
    }
}

impl ReadJobDetails for InMemory {
    /// One after the other, so in an order that is right whatever changes between two reads: who has the say over the
    /// app's memory first, then the spreads before the placements, as for a table (`specs/tla/SpreadTable.tla`), the moves
    /// after both, and what is routed last.
    async fn job_details(
        state: &AppState<Self>,
        team: &TeamId,
        (project, revision): (&ProjectId, &RevisionId),
        projects: &[ProjectId],
    ) -> Result<JobDetails, String> {
        let folder = state.uploads.for_revision(project, revision).await.map_err(said)?;
        let (alias, revisions) = state.deployments.history(project).await.map_err(said)?;
        let domains = state.custom_domains.of_projects(projects).await.map_err(said)?;
        let of = std::slice::from_ref(project);
        let says = state.servers.says_of(of).await.map_err(said)?;
        let spreads = state.servers.spreads_of(of).await.map_err(said)?;
        let placements = state.servers.placements_of(of).await.map_err(said)?;
        let moving = state.servers.moving_in(team).await.map_err(said)?;
        let routed = state.deployments.routed(projects).await.map_err(said)?;
        Ok(JobDetails { revisions, alias, says, placements, spreads, moving, domains, routed, folder })
    }
}
