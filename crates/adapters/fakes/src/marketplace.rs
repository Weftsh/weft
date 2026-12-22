//! In-memory `MarketplaceStore` (decision 0214).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::marketplace::{
    BackupRecord, MAX_BACKUPS_KEPT, MAX_SERVICES, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, ServiceChange,
};
use weft_domain::{BackupId, EnvTarget, ProjectId, ServiceId, TeamId};
use weft_ports::{MarketplaceStore, MarketplaceStoreError, NewLink, Relinked};

use crate::{MemoryEnv, MemoryProjects, lock};

/// Made `beside` the projects and the variables a link writes in, which Postgres keeps in the same database: there is
/// no store of services alone, whose links would write where nothing reads.
#[derive(Debug)]
pub struct MemoryMarketplace {
    pub(crate) services: Mutex<BTreeMap<(TeamId, MarketplaceName), MarketplaceService>>,
    by_id: Mutex<BTreeMap<ServiceId, (TeamId, MarketplaceName)>>,
    backups: Mutex<BTreeMap<ServiceId, Vec<BackupRecord>>>,
    pub(crate) backup_configs: Mutex<BTreeMap<ServiceId, MarketplaceBackupConfig>>,
    projects: MemoryProjects,
    env: MemoryEnv,
}

impl MemoryMarketplace {
    /// Takes away the variables `service` wrote in the environments `within` names, and says which those were.
    fn take_variables(
        &self,
        within: impl Fn(&ProjectId, &EnvTarget) -> bool,
        service: &ServiceId,
    ) -> BTreeSet<MarketplaceLink> {
        let mut taken = BTreeSet::new();
        lock(&self.env.values).retain(|(project, _, target), value| {
            let takes = value.service.as_ref() == Some(service) && within(project, target);
            if takes {
                taken.insert(MarketplaceLink { project: project.clone(), target: *target });
            }
            !takes
        });
        taken
    }

    pub fn beside(projects: &MemoryProjects, env: &MemoryEnv) -> Self {
        Self {
            services: Mutex::default(),
            by_id: Mutex::default(),
            backups: Mutex::default(),
            backup_configs: Mutex::default(),
            projects: projects.clone(),
            env: env.clone(),
        }
    }

    /// Forgets the project's links, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        for service in lock(&self.services).values_mut() {
            service.links.retain(|link| link.project != *project);
        }
    }
}

impl MarketplaceStore for MemoryMarketplace {
    async fn of_team(&self, team: &TeamId) -> Result<Vec<MarketplaceService>, MarketplaceStoreError> {
        let mut list: Vec<_> = lock(&self.services).values().filter(|s| &s.team == team).cloned().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    async fn find(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        Ok(lock(&self.services).get(&(team.clone(), name.clone())).cloned())
    }

    async fn find_id(
        &self,
        team: &TeamId,
        id: &ServiceId,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let Some((owned_team, name)) = lock(&self.by_id).get(id).cloned() else {
            return Ok(None);
        };
        if &owned_team != team {
            return Ok(None);
        }
        self.find(team, &name).await
    }

    async fn create(&self, service: MarketplaceService) -> Result<(), MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let key = (service.team.clone(), service.name.clone());
        if services.contains_key(&key) {
            return Err(MarketplaceStoreError::NameTaken(service.name));
        }
        if services.keys().filter(|(team, _)| team == &service.team).count() >= MAX_SERVICES {
            return Err(MarketplaceStoreError::TooMany);
        }
        lock(&self.by_id).insert(service.id.clone(), key.clone());
        services.insert(key, service);
        Ok(())
    }

    async fn change(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        change: ServiceChange,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(service) = services.get_mut(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        service.apply(change);
        Ok(Some(service.clone()))
    }

    async fn link(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        link: NewLink,
    ) -> Result<Option<Relinked>, MarketplaceStoreError> {
        // The services, then the projects, then the variables, each held until the link is whole.
        let mut services = lock(&self.services);
        let Some(service) = services.get_mut(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        let projects = lock(&self.projects.0);
        if !projects.values().any(|project| project.id == link.project && project.team == *team) {
            return Err(MarketplaceStoreError::NoProject);
        }
        let mut values = lock(&self.env.values);
        let at =
            |variable: &weft_ports::StoredEnv| (link.project.clone(), variable.name.clone(), variable.target);
        for variable in &link.variables {
            if let Some(there) = values.get(&at(variable))
                && there.service.as_ref() != Some(&service.id)
            {
                return Err(MarketplaceStoreError::VariableTaken {
                    name: variable.name.clone(),
                    target: variable.target,
                    by: there.service.clone(),
                });
            }
        }
        let mut changed = BTreeSet::new();
        for variable in &link.variables {
            values.entry(at(variable)).or_insert_with(|| {
                changed.insert(variable.target);
                variable.clone()
            });
        }
        let links =
            link.targets.iter().map(|to| MarketplaceLink { project: link.project.clone(), target: *to });
        service.links.extend(links);
        Ok(Some(Relinked { service: service.clone(), changed }))
    }

    async fn unlink(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        project: &ProjectId,
        targets: &BTreeSet<EnvTarget>,
    ) -> Result<Option<Relinked>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(service) = services.get_mut(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        service.links.retain(|link| link.project != *project || !targets.contains(&link.target));
        let wrote = service.id.clone();
        let taken = self.take_variables(|of, target| of == project && targets.contains(target), &wrote);
        let changed = taken.into_iter().map(|link| link.target).collect();
        Ok(Some(Relinked { service: service.clone(), changed }))
    }

    async fn delete(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(service) = services.remove(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        lock(&self.by_id).remove(&service.id);
        lock(&self.backup_configs).remove(&service.id);
        lock(&self.backups).remove(&service.id);
        Ok(Some(self.take_variables(|_, _| true, &service.id)))
    }

    async fn set_backup_config(&self, config: MarketplaceBackupConfig) -> Result<(), MarketplaceStoreError> {
        let mut configs = lock(&self.backup_configs);
        if configs.get(&config.service).is_none_or(|kept| kept.team == config.team) {
            configs.insert(config.service.clone(), config);
        }
        Ok(())
    }

    async fn backup_config(
        &self,
        service: &ServiceId,
    ) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
        Ok(lock(&self.backup_configs).get(service).cloned())
    }

    async fn backup_configured_ids(
        &self,
        team: &TeamId,
    ) -> Result<BTreeSet<ServiceId>, MarketplaceStoreError> {
        Ok(lock(&self.backup_configs)
            .values()
            .filter(|c| &c.team == team)
            .map(|c| c.service.clone())
            .collect())
    }

    async fn clear_backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<bool, MarketplaceStoreError> {
        let mut configs = lock(&self.backup_configs);
        match configs.get(service) {
            Some(config) if &config.team == team => Ok(configs.remove(service).is_some()),
            _ => Ok(false),
        }
    }

    async fn add_backup(&self, backup: BackupRecord) -> Result<(), MarketplaceStoreError> {
        let mut backups = lock(&self.backups);
        let list = backups.entry(backup.service.clone()).or_default();
        list.insert(0, backup);
        list.truncate(MAX_BACKUPS_KEPT);
        Ok(())
    }

    async fn backups(&self, service: &ServiceId) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        Ok(lock(&self.backups).get(service).cloned().unwrap_or_default())
    }

    async fn update_backup(
        &self,
        team: &TeamId,
        service: &ServiceId,
        id: &BackupId,
        update: weft_domain::marketplace::BackupUpdate,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        let mut backups = lock(&self.backups);
        let Some(list) = backups.get_mut(service) else {
            return Ok(None);
        };
        let Some(backup) = list.iter_mut().find(|b| &b.id == id && &b.team == team && &b.service == service)
        else {
            return Ok(None);
        };
        backup.status = update.status;
        backup.bytes = update.bytes;
        backup.finished_at = update.finished_at;
        backup.detail = update.detail;
        Ok(Some(backup.clone()))
    }

    async fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        Ok(lock(&self.backups).values().flatten().find(|b| &b.id == id && &b.team == team).cloned())
    }
}

#[cfg(test)]
mod tests {
    use crate::{MemoryEnv, MemoryMarketplace, MemoryProjects};

    fn stores() -> (MemoryMarketplace, MemoryEnv, MemoryProjects) {
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        (MemoryMarketplace::beside(&projects, &env), env, projects)
    }

    weft_testkit::marketplace_store_contract!((stores().0, ()));
    weft_testkit::marketplace_links_contract!((stores(), ()));
}
