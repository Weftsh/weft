//! In-memory `MarketplaceStore` (decision 0214).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use weft_domain::marketplace::{
    BackupRecord, BackupState, MAX_BACKUPS_KEPT, MAX_BACKUPS_OF_DELETED, MAX_FAILURES_KEPT, MAX_SERVICES,
    MarketplaceBackupConfig, MarketplaceLink, MarketplaceName, MarketplaceService, NewWork, RecordEnd,
    ServiceChange, TemplateId, WorkEnd, next_due, to_forget,
};
use weft_domain::{BackupId, EnvTarget, ProjectId, ServerId, ServiceId, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, MarketplaceStoreError, NewLink, Relinked};

use crate::activity::without_nuls;
use crate::figures::LogBeside;
use crate::marketplace_gone::remember;
use crate::room::{Room, Services};
use crate::{MemoryActivity, MemoryEnv, MemoryProjects, MemoryServers, lock};

/// Made `beside` the projects, the variables a link writes in, the activity log a failed backup is told in and the servers
/// whose memory the services hold, which Postgres keeps in the same database: there is no store of services alone, whose
/// links would write where nothing reads.
#[derive(Debug)]
pub struct MemoryMarketplace {
    pub(crate) services: Arc<Mutex<Services>>,
    by_id: Mutex<BTreeMap<ServiceId, (TeamId, MarketplaceName)>>,
    /// Every record of every team, oldest first.
    pub(crate) backups: Mutex<Vec<BackupRecord>>,
    pub(crate) backup_configs: Mutex<BTreeMap<ServiceId, MarketplaceBackupConfig>>,
    /// When each service with a schedule is next due.
    pub(crate) due: Mutex<BTreeMap<ServiceId, Timestamp>>,
    projects: MemoryProjects,
    env: MemoryEnv,
    activity: LogBeside,
    pub(crate) room: Room,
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

    pub fn beside(
        projects: &MemoryProjects,
        env: &MemoryEnv,
        activity: &MemoryActivity,
        servers: &MemoryServers,
    ) -> Self {
        let room = Room::of(servers);
        Self {
            services: Arc::clone(&room.services),
            by_id: Mutex::default(),
            backups: Mutex::default(),
            backup_configs: Mutex::default(),
            due: Mutex::default(),
            projects: projects.clone(),
            env: env.clone(),
            activity: LogBeside(activity.clone()),
            room,
        }
    }

    /// The records `of` names, newest first.
    fn records(&self, of: impl Fn(&BackupRecord) -> bool) -> Vec<BackupRecord> {
        let mut found: Vec<_> = lock(&self.backups).iter().filter(|record| of(record)).cloned().collect();
        found.reverse();
        found.sort_by_key(|record| std::cmp::Reverse(record.created_at));
        found
    }

    fn forget(&self, gone: &[BackupId]) {
        lock(&self.backups).retain(|record| !gone.contains(&record.id));
    }

    pub(crate) fn end_backup(&self, service: &ServiceId, (id, state): RecordEnd) {
        if let Some(record) = lock(&self.backups).iter_mut().find(|record| record.id == id) {
            record.state = state;
            lock(&self.activity.0.0).entries.extend(record.entry().map(without_nuls));
        }
        let kept = self.records(|record| record.service == *service);
        self.forget(&to_forget(&kept, MAX_BACKUPS_KEPT, MAX_FAILURES_KEPT));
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
        let key = (service.team.clone(), service.name.clone());
        let known = |services: &Services| {
            if services.contains_key(&key) {
                return Err(MarketplaceStoreError::NameTaken(key.1.clone()));
            }
            if services.keys().filter(|(team, _)| *team == key.0).count() >= MAX_SERVICES {
                return Err(MarketplaceStoreError::TooMany);
            }
            Ok(())
        };
        self.room.hold(service, known, |services, service| {
            lock(&self.by_id).insert(service.id.clone(), key.clone());
            services.insert(key.clone(), service);
        })
    }

    async fn change(
        &self,
        team: &TeamId,
        service: &ServiceId,
        server: &ServerId,
        change: ServiceChange,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let mut theirs = services.values_mut().filter(|s| s.team == *team && s.hears(server));
        let Some(service) = theirs.find(|s| s.id == *service) else { return Ok(None) };
        service.apply(server, change).map_err(MarketplaceStoreError::NotNow)?;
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
        let servers = lock(&self.room.servers);
        let mut services = lock(&self.services);
        let Some(service) = services.remove(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        remember(&mut lock(&self.room.gone), &servers, &service);
        lock(&self.by_id).remove(&service.id);
        lock(&self.backup_configs).remove(&service.id);
        lock(&self.due).remove(&service.id);
        let live: BTreeSet<ServiceId> = services.values().map(|service| service.id.clone()).collect();
        let left = self.records(|record| record.team == *team && !live.contains(&record.service));
        let unfinished = left.iter().filter(|record| record.state == BackupState::Pending);
        let mut gone: Vec<BackupId> = unfinished.map(|record| record.id.clone()).collect();
        gone.extend(to_forget(&left, MAX_BACKUPS_OF_DELETED, 0));
        self.forget(&gone);
        Ok(Some(self.take_variables(|_, _| true, &service.id)))
    }

    async fn set_backup_config(&self, config: MarketplaceBackupConfig) -> Result<(), MarketplaceStoreError> {
        let mut configs = lock(&self.backup_configs);
        if configs.get(&config.service).is_none_or(|kept| kept.team == config.team) {
            let was = configs.insert(config.service.clone(), config.clone());
            if was.is_none_or(|was| was.schedule != config.schedule) {
                let first = config.schedule.map(|schedule| next_due(&schedule, config.connected_at));
                let mut due = lock(&self.due);
                due.remove(&config.service);
                due.extend(first.map(|first| (config.service, first)));
            }
        }
        Ok(())
    }

    async fn backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
        Ok(lock(&self.backup_configs).get(service).filter(|config| config.team == *team).cloned())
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
            Some(config) if &config.team == team => {
                lock(&self.due).remove(service);
                Ok(configs.remove(service).is_some())
            }
            _ => Ok(false),
        }
    }

    async fn begin(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: ServiceWorkId,
        work: NewWork,
        now: Timestamp,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(kept) = services.get_mut(&(team.clone(), name.clone())) else { return Ok(None) };
        let mut service = kept.clone();
        let over = service.settle(now);
        service.begin(id, &work, now).map_err(MarketplaceStoreError::NotNow)?;
        if let Some(ended) = over {
            self.end_backup(&service.id, ended);
        }
        if let NewWork::Backup(record) = work {
            lock(&self.backups).push(*record);
        }
        *kept = service.clone();
        Ok(Some(service))
    }

    async fn finish(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: &ServiceWorkId,
        end: WorkEnd,
        now: Timestamp,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(service) = services.get_mut(&(team.clone(), name.clone())) else { return Ok(None) };
        if let Some(ended) = service.settle(now) {
            self.end_backup(&service.id, ended);
        }
        let Some(record) = service.finish(id, end, now) else { return Ok(None) };
        if let Some(ended) = record {
            self.end_backup(&service.id, ended);
        }
        Ok(Some(service.clone()))
    }

    async fn backups(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        Ok(self.records(|record| record.team == *team && record.service == *service))
    }

    async fn backups_of_deleted(
        &self,
        team: &TeamId,
        template: &TemplateId,
    ) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        let live: BTreeSet<ServiceId> = lock(&self.services).values().map(|of| of.id.clone()).collect();
        let left =
            |of: &BackupRecord| of.team == *team && of.template == *template && !live.contains(&of.service);
        Ok(self.records(left))
    }

    async fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        Ok(self.records(|record| record.team == *team && record.id == *id).pop())
    }
}

#[cfg(test)]
mod tests {
    use crate::{MemoryActivity, MemoryEnv, MemoryMarketplace, MemoryProjects, MemoryServers};

    fn told() -> (MemoryMarketplace, MemoryActivity) {
        let activity = MemoryActivity::default();
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        (MemoryMarketplace::beside(&projects, &env, &activity, &MemoryServers::default()), activity)
    }

    fn stores() -> (MemoryMarketplace, MemoryEnv, MemoryProjects) {
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        let (activity, servers) = (MemoryActivity::default(), MemoryServers::default());
        (MemoryMarketplace::beside(&projects, &env, &activity, &servers), env, projects)
    }

    fn roomed() -> (MemoryMarketplace, MemoryServers) {
        let (activity, servers) = (MemoryActivity::default(), MemoryServers::default());
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        (MemoryMarketplace::beside(&projects, &env, &activity, &servers), servers)
    }

    weft_testkit::marketplace_store_contract!((stores().0, ()));
    weft_testkit::marketplace_room_contract!((roomed(), ()));
    weft_testkit::marketplace_gone_contract!((roomed(), ()));
    weft_testkit::server_services_contract!((roomed(), ()));
    weft_testkit::marketplace_links_contract!((stores(), ()));
    weft_testkit::marketplace_work_contract!((stores().0, ()));
    weft_testkit::marketplace_schedule_contract!((told(), ()));
}
