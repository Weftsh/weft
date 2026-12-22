//! Deleting a project and everything kept for it (decision 0193): in Postgres in one transaction, in memory store
//! by store.

use weft_adapter_postgres::Deletion;
use weft_domain::{ProjectSlug, TeamId};
use weft_ports::{AbuseStore, Clock, ProjectStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

/// Deletes the team's project `name` and every row kept for it, unless the operator took it down, and what a request
/// that read it before wrote after.
pub trait DeleteProject: Sized {
    fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> impl Future<Output = Result<Deletion, String>> + Send
    where
        Self: crate::stores::Stores;

    /// Deletes the rows requests under way as a project was deleted wrote for it after (`crate::left_behind`).
    fn clear_left_behind(state: &AppState<Self>) -> impl Future<Output = Result<(), String>> + Send
    where
        Self: crate::stores::Stores;
}

impl DeleteProject for Postgres {
    async fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Deletion, String> {
        state.projects.delete_project(team, name, state.clock.now()).await.map_err(|e| e.to_string())
    }

    async fn clear_left_behind(state: &AppState<Self>) -> Result<(), String> {
        state.projects.clear_left_behind(state.clock.now()).await.map_err(|e| e.to_string())
    }
}

impl DeleteProject for InMemory {
    async fn delete_project(
        state: &AppState<Self>,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Deletion, String> {
        if let Some(project) = state.projects.find(team, name).await.map_err(|e| e.to_string())?
            && state.reports.takedown_of(&project.id).await.map_err(|e| e.to_string())?.is_some()
        {
            return Ok(Deletion::TakenDown);
        }
        let Some(project) = state.projects.forget_project(team, name) else {
            return Ok(Deletion::NoProject);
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
        state.reports.project_deleted(id, name);
        state.accounts.forget_agent_tokens(team, name);
        state.accounts.forget_named_in(id);
        Ok(Deletion::Gone { domains })
    }

    /// What is in memory goes with this process.
    async fn clear_left_behind(_: &AppState<Self>) -> Result<(), String> {
        Ok(())
    }
}
