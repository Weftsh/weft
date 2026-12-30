//! How a service goes in memory: by a delete, or as its last backup is complete.

use std::collections::BTreeSet;

use weft_domain::marketplace::{
    BackupState, MAX_BACKUPS_OF_DELETED, MarketplaceLink, MarketplaceName, WorkEnd, to_forget,
};
use weft_domain::{BackupId, ServerId, ServerRecord, ServiceId, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{Deletes, Finished, MarketplaceStoreError};

use crate::marketplace_gone::remember;
use crate::room::Services;
use crate::{MemoryMarketplace, lock};

type Servers = std::collections::BTreeMap<ServerId, ServerRecord>;

impl MemoryMarketplace {
    pub(crate) fn delete_service(
        &self,
        of: &(TeamId, MarketplaceName),
        which: Deletes,
    ) -> Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError> {
        let servers = lock(&self.room.servers);
        let mut services = lock(&self.services);
        if let Some(service) = services.get(of).filter(|of| which == Deletes::NeverRan && !of.never_ran()) {
            return Err(MarketplaceStoreError::NotNow(service.status));
        }
        Ok(self.remove(&servers, &mut services, of))
    }

    pub(crate) fn finish_work(
        &self,
        of: &(TeamId, MarketplaceName),
        id: &ServiceWorkId,
        end: WorkEnd,
        now: Timestamp,
    ) -> Option<Finished> {
        let servers = lock(&self.room.servers);
        let mut services = lock(&self.services);
        let service = services.get_mut(of)?;
        if let Some(ended) = service.settle(now) {
            self.end_backup(&service.id, &ended);
        }
        let record = service.finish(id, end, now)?;
        if let Some(ended) = &record {
            self.end_backup(&service.id, ended);
        }
        let Some(deletion) = record.and_then(|ended| ended.deletes()) else {
            return Some(Finished::There(Box::new(service.clone())));
        };
        let taken = self.remove(&servers, &mut services, of)?;
        Some(Finished::Deleted { taken, deletion })
    }

    /// Removes the service, and says where the variables it wrote were: the one way a service goes.
    fn remove(
        &self,
        servers: &Servers,
        services: &mut Services,
        of: &(TeamId, MarketplaceName),
    ) -> Option<BTreeSet<MarketplaceLink>> {
        let service = services.remove(of)?;
        remember(&mut lock(&self.room.gone), servers, &service);
        lock(&self.by_id).remove(&service.id);
        lock(&self.backup_configs).remove(&service.id);
        lock(&self.due).remove(&service.id);
        let live: BTreeSet<ServiceId> = services.values().map(|service| service.id.clone()).collect();
        let left = self.records(|record| record.team == of.0 && !live.contains(&record.service));
        let unfinished = left.iter().filter(|record| record.state == BackupState::Pending);
        let mut gone: Vec<BackupId> = unfinished.map(|record| record.id.clone()).collect();
        gone.extend(to_forget(&left, MAX_BACKUPS_OF_DELETED, 0));
        self.forget(&gone);
        Some(self.take_variables(|_, _| true, &service.id))
    }
}
