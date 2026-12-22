use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::{
    AccessPolicy, FirewallChange, FreezePolicy, Project, ProjectId, ProjectSlug, RepoRef, RootDirectory,
    TeamId,
};
use weft_ports::{FirewallChanged, ProjectStore, ProjectStoreError};

use crate::lock;

/// Projects in memory, keyed by (team, name) so uniqueness is checked and enforced under one lock. Every clone is the
/// same store.
#[derive(Debug, Clone, Default)]
pub struct MemoryProjects(pub(crate) Arc<Mutex<BTreeMap<(TeamId, ProjectSlug), Project>>>);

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

    async fn named(&self, name: &ProjectSlug) -> Result<Option<Project>, ProjectStoreError> {
        Ok(lock(&self.0).values().find(|p| p.name == *name).cloned())
    }

    async fn by_scope(&self, scope: &str) -> Result<Option<Project>, ProjectStoreError> {
        Ok(lock(&self.0).values().find(|p| weft_domain::project_scope(&p.id) == scope).cloned())
    }

    async fn by_id(&self, id: &ProjectId) -> Result<Option<Project>, ProjectStoreError> {
        Ok(lock(&self.0).values().find(|p| p.id == *id).cloned())
    }

    async fn with_repo(&self, repo: &RepoRef) -> Result<Vec<Project>, ProjectStoreError> {
        let mut found: Vec<Project> = lock(&self.0).values().filter(|p| p.repo == *repo).cloned().collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        Ok(lock(&self.0).iter().filter(|((t, _), _)| t == team).map(|(_, p)| p.clone()).collect())
    }

    async fn all(&self) -> Result<Vec<Project>, ProjectStoreError> {
        let mut all: Vec<Project> = lock(&self.0).values().cloned().collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(all)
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

    async fn set_production_branch(
        &self,
        project: &ProjectId,
        branch: &str,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        branch.clone_into(&mut found.production_branch);
        Ok(true)
    }

    async fn set_branch_previews_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.branch_previews_enabled = enabled;
        Ok(true)
    }

    async fn set_auto_deploy(&self, project: &ProjectId, enabled: bool) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.auto_deploy = enabled;
        Ok(true)
    }

    async fn set_worker_only(&self, project: &ProjectId, enabled: bool) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.worker_only = enabled;
        Ok(true)
    }

    async fn set_uptime_alerts_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.uptime_alerts_enabled = enabled;
        Ok(true)
    }

    async fn set_uptime_recovery_alerts(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.uptime_recovery_alerts = enabled;
        Ok(true)
    }

    async fn set_downtime_alert_delay_seconds(
        &self,
        project: &ProjectId,
        seconds: Option<u32>,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.downtime_alert_delay_seconds = seconds;
        Ok(true)
    }

    async fn set_pause_alerts_during_deploy(
        &self,
        project: &ProjectId,
        pause: Option<bool>,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.pause_alerts_during_deploy = pause;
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

    async fn set_freeze(&self, project: &ProjectId, freeze: FreezePolicy) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.freeze = freeze;
        Ok(true)
    }

    async fn set_build(
        &self,
        project: &ProjectId,
        build: &weft_domain::ProjectBuild,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.build = build.clone();
        Ok(true)
    }

    async fn set_imported_from(&self, project: &ProjectId, vercel: &str) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.imported_from = Some(vercel.to_owned());
        Ok(true)
    }

    async fn change_firewall(
        &self,
        project: &ProjectId,
        change: FirewallChange,
    ) -> Result<FirewallChanged, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else {
            return Ok(FirewallChanged::NoProject);
        };
        // Changed on a copy, so a refused change leaves the firewall as it was.
        let mut firewall = found.firewall.clone();
        Ok(match firewall.apply(change) {
            Err(refused) => FirewallChanged::Refused(refused),
            Ok(changed) => {
                found.firewall = firewall.clone();
                FirewallChanged::Made { firewall, changed }
            }
        })
    }
}

impl MemoryProjects {
    /// Forgets the team's project `name`, for deleting it (decision 0193); `None` when the team has none.
    pub fn forget_project(&self, team: &TeamId, name: &ProjectSlug) -> Option<Project> {
        lock(&self.0).remove(&(team.clone(), name.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::project_store_contract!((MemoryProjects::default(), ()));
}
