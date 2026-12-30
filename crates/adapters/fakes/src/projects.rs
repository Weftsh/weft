use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use weft_domain::{
    DeployPaths, FirewallChange, Project, ProjectId, ProjectSlug, RepoRef, RevisionId, RootDirectory,
    ServerId, Stop, Stopping, TeamId, Timestamp,
};
use weft_ports::{FirewallChanged, ProjectStore, ProjectStoreError, Settings};

use crate::lock;

/// Projects in memory, keyed by (team, name) so uniqueness is checked and enforced under one lock. Every clone is the
/// same store. `fail` makes finding one by its scope or id, listing a team's or all, and noting or starting by a deploy
/// fail, as a database out of reach.
#[derive(Debug, Clone, Default)]
pub struct MemoryProjects(
    pub(crate) Arc<Mutex<BTreeMap<(TeamId, ProjectSlug), Project>>>,
    Arc<AtomicBool>,
    /// The deploys others note first (`others_note`).
    Arc<Mutex<Vec<RevisionId>>>,
);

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

    async fn by_scope(&self, scope: &str) -> Result<Option<Project>, ProjectStoreError> {
        self.reached()?;
        Ok(lock(&self.0).values().find(|p| weft_domain::project_scope(&p.id) == scope).cloned())
    }

    async fn by_id(&self, id: &ProjectId) -> Result<Option<Project>, ProjectStoreError> {
        self.reached()?;
        Ok(lock(&self.0).values().find(|p| p.id == *id).cloned())
    }

    async fn with_repo(&self, repo: &RepoRef) -> Result<Vec<Project>, ProjectStoreError> {
        let mut found: Vec<Project> = lock(&self.0).values().filter(|p| p.repo == *repo).cloned().collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectStoreError> {
        self.reached()?;
        Ok(lock(&self.0).iter().filter(|((t, _), _)| t == team).map(|(_, p)| p.clone()).collect())
    }

    async fn all(&self) -> Result<Vec<Project>, ProjectStoreError> {
        self.reached()?;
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

    async fn set_deploy_paths(
        &self,
        project: &ProjectId,
        paths: &DeployPaths,
    ) -> Result<bool, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(false) };
        found.deploy_paths = paths.clone();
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

    async fn change_settings(
        &self,
        project: &ProjectId,
        change: &mut (dyn FnMut(&mut Settings) -> bool + Send),
    ) -> Result<Option<Project>, ProjectStoreError> {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return Ok(None) };
        let mut settings = Settings::of(found);
        if change(&mut settings) {
            settings.set(found);
        }
        Ok(Some(found.clone()))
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

    async fn start(&self, project: &ProjectId) -> Result<bool, ProjectStoreError> {
        Ok(self.change_stop(project, |stopped| stopped.take().is_some()))
    }

    async fn starts_with(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        number: u64,
        over: Option<&RevisionId>,
    ) -> Result<bool, ProjectStoreError> {
        self.reached()?;
        if let Some(other) = lock(&self.2).pop() {
            self.change_stop(project, |stopped| {
                stopped.as_mut().is_some_and(|stop| stop.starts_with.replace(other).is_none())
            });
        }
        Ok(self.change_stop(project, |stopped| {
            stopped
                .as_mut()
                .filter(|stop| stop.number == number && stop.starts_with.as_ref() == over)
                .is_some_and(|stop| stop.starts_with.replace(revision.clone()).as_ref() != Some(revision))
        }))
    }

    async fn started_by(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<bool, ProjectStoreError> {
        self.reached()?;
        Ok(self.change_stop(project, |stopped| {
            stopped.take_if(|stop| stop.starts_with.as_ref() == Some(revision)).is_some()
        }))
    }

    async fn ended_on(
        &self,
        project: &ProjectId,
        server: &ServerId,
        number: u64,
    ) -> Result<bool, ProjectStoreError> {
        Ok(self.change_stop(project, |stopped| {
            stopped.as_mut().is_some_and(|stop| stop.number == number && stop.waits.remove(server))
        }))
    }
}

impl MemoryProjects {
    /// What `change` says of the project's stop, made under the lock; false for a project it does not have.
    fn change_stop(&self, project: &ProjectId, change: impl FnOnce(&mut Option<Stop>) -> bool) -> bool {
        let mut projects = lock(&self.0);
        let Some(found) = projects.values_mut().find(|p| p.id == *project) else { return false };
        change(&mut found.stopped)
    }

    /// Stops the team's project `name`, which then waits for `servers` (decision 1829).
    pub fn stop_project(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
        by: &str,
        at: Timestamp,
        servers: BTreeSet<ServerId>,
    ) -> Stopping {
        let mut projects = lock(&self.0);
        let Some(project) = projects.get_mut(&(team.clone(), name.clone())) else {
            return Stopping::NoProject;
        };
        project.stops += 1;
        if let Some(stop) = project.stopped.as_mut().filter(|stop| stop.starts_with.is_none()) {
            stop.number = project.stops;
            return Stopping::Again(stop.clone());
        }
        let stop = Stop { number: project.stops, by: by.to_owned(), at, starts_with: None, waits: servers };
        project.stopped = Some(stop.clone());
        Stopping::Stopped(stop)
    }

    /// Right before each of the next notes of a deploy that starts a project, another request notes one of `deploys`, the
    /// last first: what others do between a read of the project and the note.
    pub fn others_note(&self, deploys: Vec<RevisionId>) {
        *lock(&self.2) = deploys;
    }

    /// Makes what the type names fail (`true`), or work again (`false`).
    pub fn fail(&self, failing: bool) {
        self.1.store(failing, Ordering::SeqCst);
    }

    fn reached(&self) -> Result<(), ProjectStoreError> {
        if self.1.load(Ordering::SeqCst) {
            return Err(ProjectStoreError::Unavailable("the fake projects were told to fail".to_owned()));
        }
        Ok(())
    }

    /// Forgets the team's project `name`, for deleting it (decision 0193); `None` when the team has none.
    pub fn forget_project(&self, team: &TeamId, name: &ProjectSlug) -> Option<Project> {
        lock(&self.0).remove(&(team.clone(), name.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::project_store_contract!((MemoryProjects::default(), ()));

    #[test]
    fn forgets_the_memory_of_a_deleted_project() {
        let projects = MemoryProjects::default();
        let delete = async |project: &Project| {
            projects.forget_project(&project.team, &project.name).unwrap();
        };
        weft_testkit::block_on(weft_testkit::project_memory::forgets_the_memory_of_a_deleted_project(
            &projects, delete,
        ));
    }
}
