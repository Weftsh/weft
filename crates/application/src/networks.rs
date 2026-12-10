//! A team's private networks (decision 0167): made, changed and shown by the names people type, kept by the
//! network store, which makes each change to a network as it holds it, so two people changing one at once both
//! have their way.

use std::collections::BTreeSet;

use weft_domain::network::{Network, NetworkChange, NetworkError, NetworkName};
use weft_domain::{Project, ProjectId, ProjectSlug, TeamId};
use weft_ports::{NetworkStore, NetworkStoreError, ProjectStore};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetworksError {
    #[error("{0}")]
    Invalid(#[from] NetworkError),
    #[error("the team already has a network named {0}")]
    NameTaken(NetworkName),
    #[error("a team has at most {} networks: delete one first", weft_domain::network::MAX_NETWORKS)]
    TooMany,
    #[error("the team has no network named {0}")]
    NoNetwork(String),
    #[error("the team has no project named {0}")]
    NoProject(String),
    #[error("networks are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<NetworkStoreError> for NetworksError {
    fn from(error: NetworkStoreError) -> Self {
        match error {
            NetworkStoreError::NameTaken(name) => Self::NameTaken(name),
            NetworkStoreError::TooMany => Self::TooMany,
            NetworkStoreError::Refused(refused) => Self::Invalid(refused),
            NetworkStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// A network and the names of the projects it holds, in order; a project since deleted is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub network: Network,
    pub projects: Vec<ProjectSlug>,
}

/// The ports the network use cases need.
#[derive(Debug)]
pub struct Networks<'a, N, P> {
    pub networks: &'a N,
    pub projects: &'a P,
}

impl<N: NetworkStore, P: ProjectStore> Networks<'_, N, P> {
    /// The team's networks, by name.
    pub async fn list(&self, team: &TeamId) -> Result<Vec<Shown>, NetworksError> {
        let networks = self.networks.of_team(team).await?;
        let projects = self.team_projects(team).await?;
        Ok(networks.into_iter().map(|network| shown(network, &projects)).collect())
    }

    pub async fn show(&self, team: &TeamId, name: &str) -> Result<Shown, NetworksError> {
        let network = self.networks.find(team, &NetworkName::parse(name)?).await?;
        let network = network.ok_or_else(|| NetworksError::NoNetwork(name.to_owned()))?;
        Ok(shown(network, &self.team_projects(team).await?))
    }

    /// Makes an empty network.
    pub async fn create(&self, team: &TeamId, name: &str) -> Result<Shown, NetworksError> {
        let network = Network::new(team.clone(), NetworkName::parse(name)?);
        self.networks.create(network.clone()).await?;
        Ok(Shown { network, projects: Vec::new() })
    }

    /// Whether the team had it.
    pub async fn delete(&self, team: &TeamId, name: &str) -> Result<bool, NetworksError> {
        Ok(self.networks.delete(team, &NetworkName::parse(name)?).await?)
    }

    /// Puts the team's project named `project` in the network.
    pub async fn add(&self, team: &TeamId, name: &str, project: &str) -> Result<Shown, NetworksError> {
        let project = self.project(team, project).await?;
        self.change(team, name, NetworkChange::Add(BTreeSet::from([project.id]))).await
    }

    /// Takes the team's project named `project` out of the network.
    pub async fn remove(&self, team: &TeamId, name: &str, project: &str) -> Result<Shown, NetworksError> {
        let project = self.project(team, project).await?;
        self.change(team, name, NetworkChange::Remove(project.id)).await
    }

    /// Whether a preview with no partner of its branch reaches the other project's production.
    pub async fn previews_reach_production(
        &self,
        team: &TeamId,
        name: &str,
        on: bool,
    ) -> Result<Shown, NetworksError> {
        self.change(team, name, NetworkChange::PreviewsReachProduction(on)).await
    }

    async fn change(&self, team: &TeamId, name: &str, change: NetworkChange) -> Result<Shown, NetworksError> {
        let changed = self.networks.change(team, &NetworkName::parse(name)?, change).await?;
        let network = changed.ok_or_else(|| NetworksError::NoNetwork(name.to_owned()))?;
        Ok(shown(network, &self.team_projects(team).await?))
    }

    async fn project(&self, team: &TeamId, name: &str) -> Result<Project, NetworksError> {
        let slug = ProjectSlug::parse(name).map_err(|_| NetworksError::NoProject(name.to_owned()))?;
        let found = self.projects.find(team, &slug).await.map_err(unavailable)?;
        found.ok_or_else(|| NetworksError::NoProject(name.to_owned()))
    }

    async fn team_projects(&self, team: &TeamId) -> Result<Vec<Project>, NetworksError> {
        self.projects.list(team).await.map_err(unavailable)
    }
}

fn unavailable(error: impl std::fmt::Display) -> NetworksError {
    NetworksError::Unavailable(error.to_string())
}

fn shown(network: Network, projects: &[Project]) -> Shown {
    let held = |id: &ProjectId| projects.iter().find(|project| &project.id == id).map(|p| p.name.clone());
    let mut names: Vec<ProjectSlug> = network.projects.iter().filter_map(held).collect();
    names.sort();
    Shown { network, projects: names }
}

/// `on` or `off`, as people write it.
pub fn on_or_off(state: &str) -> Option<bool> {
    match state.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
#[path = "networks_tests.rs"]
mod tests;
