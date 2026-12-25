//! Reading all that `app_key.get` shows of one project (decision 0265): in Postgres in one statement, in memory store by
//! store.

use weft_adapter_postgres::ProjectKey;
use weft_domain::{ProjectSlug, TeamId};
use weft_ports::{AppKeyStore, DeploymentStore, ProjectStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadProjectKey: Sized {
    /// Production's key of `team`'s project called `name`, and what production serves. None where the team has no such
    /// project.
    fn project_key(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> impl Future<Output = Result<Option<ProjectKey>, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadProjectKey for Postgres {
    async fn project_key(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<ProjectKey>, String> {
        state.production_keys.project_key(team, name).await.map_err(said)
    }
}

impl ReadProjectKey for InMemory {
    async fn project_key(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<ProjectKey>, String> {
        let Some(project) = state.projects.find(team, name).await.map_err(said)? else { return Ok(None) };
        let production = state.production_keys.production(&project.id).await.map_err(said)?;
        let alias = state.deployments.alias(&project.id).await.map_err(said)?;
        let Some(id) = alias.current() else {
            return Ok(Some(ProjectKey { production, ..ProjectKey::default() }));
        };
        Ok(Some(ProjectKey {
            production,
            serves: Some(id.clone()),
            revision: state.deployments.revision(&project.id, id).await.map_err(said)?,
            given: state.production_keys.given(&project.id, id).await.map_err(said)?,
        }))
    }
}
