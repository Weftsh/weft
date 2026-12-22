//! Deleting a project and everything kept for it (decision 0193): in Postgres in one transaction, in memory store
//! by store.

use weft_domain::{ProjectSlug, TeamId};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

/// Deletes the team's project `name` and every row kept for it. Answers the custom domains that pointed at it, or
/// `None` when the team has no project of that name.
pub trait DeleteProject: Sized {
    fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> impl Future<Output = Result<Option<Vec<String>>, String>> + Send
    where
        Self: crate::stores::Stores;
}

impl DeleteProject for Postgres {
    async fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<Vec<String>>, String> {
        state
            .projects
            .delete_project(team, name)
            .await
            .map(|gone| gone.map(|gone| gone.domains))
            .map_err(|e| e.to_string())
    }
}

impl DeleteProject for InMemory {
    async fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<Vec<String>>, String> {
        let Some(project) = state.projects.forget_project(team, name) else {
            return Ok(None);
        };
        let id = &project.id;
        let domains = state.custom_domains.forget_project(id);
        state.deployments.forget_project(id);
        state.jobs.forget_project(id);
        state.env.forget_project(id);
        state.logs.forget_project(id);
        state.bypass_tokens.forget_project(id);
        state.servers.forget_project(id);
        state.metrics.forget_project(id);
        state.uptime.forget_project(id);
        state.background_jobs.forget_project(id);
        state.disk_writes.forget_project(id);
        state.uploads.forget_project(id);
        state.app_states.forget_project(id);
        state.networks.forget_project(id);
        state.marketplace.forget_project(id);
        state.share_links.forget_project(id);
        state.production_keys.forget_project(id);
        state.reports.forget_project(id);
        state.accounts.forget_agent_tokens(team, name);
        state.accounts.forget_named_in(id);
        Ok(Some(domains))
    }
}
