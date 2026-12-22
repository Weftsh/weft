//! Where a team's marketplace services are kept (decision 0214): instances, project links, BYO-S3 backup
//! config, and backup records.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::marketplace::{
    BackupRecord, BackupUpdate, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceChange,
};
use weft_domain::{BackupId, ServiceId, TeamId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceStoreError {
    #[error("the team already has a marketplace service named {0}")]
    NameTaken(MarketplaceName),
    #[error("a team has at most {} marketplace services", weft_domain::marketplace::MAX_SERVICES)]
    TooMany,
    #[error("marketplace services are unavailable: {0}")]
    Unavailable(String),
}

/// A team's marketplace services and their backups.
///
/// - `of_team` / `find` / `find_id` read instances with their links.
/// - `create` refuses a duplicate name and a team past `MAX_SERVICES`, under one lock.
/// - `change` applies one `ServiceChange` while holding the row, so concurrent links both land.
/// - Backup config is one row per service; backups are appended and listed newest first.
pub trait MarketplaceStore: Send + Sync {
    fn of_team(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<MarketplaceService>, MarketplaceStoreError>> + Send;

    fn find(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> impl Future<Output = Result<Option<MarketplaceService>, MarketplaceStoreError>> + Send;

    fn find_id(
        &self,
        team: &TeamId,
        id: &ServiceId,
    ) -> impl Future<Output = Result<Option<MarketplaceService>, MarketplaceStoreError>> + Send;

    fn create(
        &self,
        service: MarketplaceService,
    ) -> impl Future<Output = Result<(), MarketplaceStoreError>> + Send;

    fn change(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        change: ServiceChange,
    ) -> impl Future<Output = Result<Option<MarketplaceService>, MarketplaceStoreError>> + Send;

    fn delete(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> impl Future<Output = Result<bool, MarketplaceStoreError>> + Send;

    /// Keeps `config` in place of the service's last. One said for another team than the service's is not kept.
    fn set_backup_config(
        &self,
        config: MarketplaceBackupConfig,
    ) -> impl Future<Output = Result<(), MarketplaceStoreError>> + Send;

    fn backup_config(
        &self,
        service: &ServiceId,
    ) -> impl Future<Output = Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError>> + Send;

    /// Service ids on `team` that have BYO-S3 backup credentials configured (for list without N+1).
    fn backup_configured_ids(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<BTreeSet<ServiceId>, MarketplaceStoreError>> + Send;

    fn clear_backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> impl Future<Output = Result<bool, MarketplaceStoreError>> + Send;

    fn add_backup(
        &self,
        backup: BackupRecord,
    ) -> impl Future<Output = Result<(), MarketplaceStoreError>> + Send;

    fn backups(
        &self,
        service: &ServiceId,
    ) -> impl Future<Output = Result<Vec<BackupRecord>, MarketplaceStoreError>> + Send;

    fn update_backup(
        &self,
        team: &TeamId,
        service: &ServiceId,
        id: &BackupId,
        update: BackupUpdate,
    ) -> impl Future<Output = Result<Option<BackupRecord>, MarketplaceStoreError>> + Send;

    fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> impl Future<Output = Result<Option<BackupRecord>, MarketplaceStoreError>> + Send;
}
