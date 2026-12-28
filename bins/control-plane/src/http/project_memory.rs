//! How much memory a project's apps get (decision 0257): what `projects.update` asks for, held to what the team's servers
//! have before anything is changed, and what `projects.get` says of it.

use weft_application::{ProjectError, WhereTo};
use weft_contracts::{AppMemoryView, ErrorCode, MemoryView, UpdateProject};
use weft_domain::{EnvTarget, MemoryFigure, Project, TeamId};
use weft_ports::ServerStore;

use super::agent::unavailable;
use super::failure::Failure;
use crate::audit::AlsoNamed;
use crate::state::{AppState, Stores};

/// What an update asks for, each environment's where it says one.
pub(super) struct Asked {
    previews: Option<MemoryFigure>,
    production: Option<MemoryFigure>,
}

impl Asked {
    pub(super) fn read(input: &UpdateProject) -> Result<Self, Failure> {
        let figure = |said: &Option<String>| {
            let read = said.as_deref().map(MemoryFigure::parse).transpose();
            read.map_err(|error| Failure::new(ErrorCode::InvalidInput, error.to_string()))
        };
        Ok(Self { previews: figure(&input.memory_previews)?, production: figure(&input.memory_production)? })
    }

    fn is_nothing(&self) -> bool {
        self.previews.is_none() && self.production.is_none()
    }

    /// Refuses what no server of `team`, whose project `name` is, could hold. For `default`, or nothing, nothing is read.
    pub(super) async fn fits<S: Stores>(
        &self,
        state: &AppState<S>,
        team: &TeamId,
        name: &str,
    ) -> Result<(), Failure> {
        let asked: Vec<MemoryFigure> = [self.previews, self.production].into_iter().flatten().collect();
        if asked.iter().all(|figure| *figure == MemoryFigure::DEFAULT) {
            return Ok(());
        }
        // A project that is not the team's is not found, whatever is asked of it.
        state.projects().get(team, name).await?;
        let servers = state.servers.list(team).await.map_err(unavailable)?;
        let provider = |kind| state.provider(kind);
        match state.clouds(team).too_much_memory(&asked, &servers, provider).await.map_err(unavailable)? {
            Some(why) => Err(Failure::new(ErrorCode::InvalidInput, why.to_string())),
            None => Ok(()),
        }
    }

    /// Keeps it, from the next deploy of each. What it changed is for the activity log, both figures before and after.
    pub(super) async fn keep<S: Stores>(
        &self,
        state: &AppState<S>,
        team: &TeamId,
        name: &str,
    ) -> Result<Option<AlsoNamed>, ProjectError> {
        if self.is_nothing() {
            return Ok(None);
        }
        let (project, before) =
            state.projects().set_memory(team, name, self.previews, self.production).await?;
        let now = project.memory;
        Ok((before != now).then(|| AlsoNamed(format!("memory was {before}; now {now}"))))
    }
}

/// The memory of `project`'s production and previews, by where the team's apps are and go.
pub(super) fn view(to: &WhereTo, project: &Project) -> MemoryView {
    let as_it_stands = |said: AppMemoryView, environment: EnvTarget| {
        let now = to.memory_of(&(project.id.clone(), environment));
        AppMemoryView {
            next_deploy_mb: now.next_mb,
            now_mb: now.aside_mb,
            older_agent_mb: now.older_agent.as_ref().and_then(|older| older.spread_mb),
            older_agent: now.older_agent.map(|older| older.server.to_string()),
            ..said
        }
    };
    let said = MemoryView::of(&project.memory);
    MemoryView {
        previews: as_it_stands(said.previews, EnvTarget::Preview),
        production: as_it_stands(said.production, EnvTarget::Production),
    }
}

#[cfg(test)]
#[path = "project_memory_tests.rs"]
mod tests;
