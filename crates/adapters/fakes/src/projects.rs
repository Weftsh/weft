use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{AccessPolicy, Project, ProjectId, ProjectSlug, RootDirectory, TeamId};
use weft_ports::{ProjectStore, ProjectStoreError};

use crate::lock;

/// Projects in memory, keyed by (team, name) so uniqueness is checked and enforced under one lock.
#[derive(Debug, Default)]
pub struct MemoryProjects(Mutex<BTreeMap<(TeamId, ProjectSlug), Project>>);

impl ProjectStore for MemoryProjects {
    async fn create(&self, project: Project) -> Result<(), ProjectStoreError> {
        let mut projects = lock(&self.0);
        let key = (project.team.clone(), project.name.clone());
        if projects.contains_key(&key) {
            return Err(ProjectStoreError::NameTaken(project.name));
        }
        projects.insert(key, project);
        Ok(())
    }

    async fn find(&self, team: &TeamId, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        Ok(lock(&self.0).get(&(team.clone(), name.clone())).cloned())
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        Ok(lock(&self.0).iter().filter(|((t, _), _)| t == team).map(|(_, p)| p.clone()).collect())
    }

    async fn set_root(
        &self,
        project: &ProjectId,
        root: Option<&RootDirectory>,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.root = root.cloned();
        Ok(true)
    }

    async fn set_access(
        &self,
        project: &ProjectId,
        access: &AccessPolicy,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.access = access.clone();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::project_store_contract!((MemoryProjects::default(), ()));
}
