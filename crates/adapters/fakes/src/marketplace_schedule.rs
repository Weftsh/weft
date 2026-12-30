//! Services backed up by themselves, in memory (decision 0214).

use weft_domain::marketplace::{BackupRecord, MarketplaceName, MarketplaceService};
use weft_domain::{BackupId, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{MarketplaceStoreError, ScheduledBackups};

use crate::{MemoryMarketplace, lock};

impl ScheduledBackups for MemoryMarketplace {
    async fn due(&self, now: Timestamp) -> Result<Vec<(TeamId, MarketplaceName)>, MarketplaceStoreError> {
        let services = lock(&self.services);
        let due = lock(&self.due);
        let is_due = |of: &&MarketplaceService| {
            let over = of.work.as_ref().is_some_and(|work| work.until <= now);
            over || due.get(&of.id).is_some_and(|at| *at <= now)
        };
        Ok(services.values().filter(is_due).map(|of| (of.team.clone(), of.name.clone())).collect())
    }

    async fn take_turn(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        ids: (ServiceWorkId, BackupId),
        now: Timestamp,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        let mut services = lock(&self.services);
        let Some(service) = services.get_mut(&(team.clone(), name.clone())) else { return Ok(None) };
        if let Some(ended) = service.settle(now) {
            self.end_backup(&service.id, &ended);
        }
        let config = lock(&self.backup_configs).get(&service.id).cloned();
        let mut due = lock(&self.due);
        let was = due.get(&service.id).copied();
        let Some((next, begun)) = config.and_then(|config| service.take_turn(&config, was, ids, now)) else {
            return Ok(None);
        };
        due.insert(service.id.clone(), next);
        lock(&self.backups).extend(begun.clone());
        Ok(begun)
    }
}
