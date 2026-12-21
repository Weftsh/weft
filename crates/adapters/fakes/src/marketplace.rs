//! In-memory `MarketplaceStore` (decision 0214).

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::marketplace::{
    BackupRecord, BackupStatus, MAX_BACKUPS_KEPT, MAX_SERVICES, MarketplaceBackupConfig, MarketplaceName,
    MarketplaceService, ServiceChange,
};
use weft_domain::{BackupId, ServiceId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, MarketplaceStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryMarketplace {
    services: Mutex<BTreeMap<(TeamId, MarketplaceName), MarketplaceService>>,
    by_id: Mutex<BTreeMap<ServiceId, (TeamId, MarketplaceName)>>,
    backups: Mutex<BTreeMap<ServiceId, Vec<BackupRecord>>>,
    backup_configs: Mutex<BTreeMap<ServiceId, MarketplaceBackupConfig>>,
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

    async fn delete(&self, team: &TeamId, name: &MarketplaceName) -> Result<bool, MarketplaceStoreError> {
        let Some(service) = lock(&self.services).remove(&(team.clone(), name.clone())) else {
            return Ok(false);
        };
        lock(&self.by_id).remove(&service.id);
        lock(&self.backup_configs).remove(&service.id);
        lock(&self.backups).remove(&service.id);
        Ok(true)
    }

    async fn set_backup_config(&self, config: MarketplaceBackupConfig) -> Result<(), MarketplaceStoreError> {
        lock(&self.backup_configs).insert(config.service.clone(), config);
        Ok(())
    }

    async fn backup_config(
        &self,
        service: &ServiceId,
    ) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
        Ok(lock(&self.backup_configs).get(service).cloned())
    }

    async fn clear_backup_config(&self, service: &ServiceId) -> Result<bool, MarketplaceStoreError> {
        Ok(lock(&self.backup_configs).remove(service).is_some())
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
        id: &BackupId,
        status: BackupStatus,
        bytes: Option<u64>,
        finished_at: Option<Timestamp>,
        detail: Option<String>,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        let mut backups = lock(&self.backups);
        for list in backups.values_mut() {
            if let Some(backup) = list.iter_mut().find(|b| &b.id == id) {
                backup.status = status;
                backup.bytes = bytes;
                backup.finished_at = finished_at;
                backup.detail = detail;
                return Ok(Some(backup.clone()));
            }
        }
        Ok(None)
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
    use super::MemoryMarketplace;

    weft_testkit::marketplace_store_contract!((MemoryMarketplace::default(), ()));
}
