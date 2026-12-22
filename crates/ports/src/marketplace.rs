//! Where a team's marketplace services are kept (decision 0214): instances, project links, BYO-S3 backup
//! config, and backup records.

use std::future::Future;

use std::collections::BTreeSet;

use weft_domain::marketplace::{
    BackupRecord, BackupUpdate, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, ServiceChange,
};
use weft_domain::{BackupId, EnvName, EnvTarget, ProjectId, ServiceId, TeamId};

use crate::StoredEnv;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceStoreError {
    #[error("the team already has a marketplace service named {0}")]
    NameTaken(MarketplaceName),
    #[error("a team has at most {} marketplace services", weft_domain::marketplace::MAX_SERVICES)]
    TooMany,
    /// A link never takes the place of a value the team set, or of another service's (`by`).
    #[error("the project already has {name} in {target}")]
    VariableTaken { name: EnvName, target: EnvTarget, by: Option<ServiceId> },
    #[error("the team has no such project")]
    NoProject,
    #[error("marketplace services are unavailable: {0}")]
    Unavailable(String),
}

/// What linking a service to a project writes: a link for each environment, and there each variable the service exports,
/// sealed for the project and naming the service (`StoredEnv::service`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLink {
    pub project: ProjectId,
    pub targets: BTreeSet<EnvTarget>,
    pub variables: Vec<StoredEnv>,
}

/// A service as a link or an unlink left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relinked {
    pub service: MarketplaceService,
    /// The project's environments whose variables are not as they were: what runs there has yet to take the change.
    pub changed: BTreeSet<EnvTarget>,
}

/// A team's marketplace services and their backups.
///
/// - `of_team` / `find` / `find_id` read instances with their links.
/// - `create` refuses a duplicate name and a team past `MAX_SERVICES`, under one lock.
/// - `change` applies one `ServiceChange` while holding the row, and touches no link.
/// - `link`, `unlink` and `delete` change links and the variables they wrote in one step, all or nothing, holding the
///   service, so what stops halfway leaves neither a link without its variables nor variables no service answers for.
///   - `link` writes a variable only where the project has none; the service's own stays as it is. One the team set, or
///     another service wrote, refuses the whole link (`VariableTaken`), as does a project that is gone (`NoProject`).
///   - `unlink` and `delete` take away only what this service wrote: a value set by hand since stays.
///   - `delete` answers where variables went, `None` when the team has no such service.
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

    fn link(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        link: NewLink,
    ) -> impl Future<Output = Result<Option<Relinked>, MarketplaceStoreError>> + Send;

    fn unlink(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        project: &ProjectId,
        targets: &BTreeSet<EnvTarget>,
    ) -> impl Future<Output = Result<Option<Relinked>, MarketplaceStoreError>> + Send;

    fn delete(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> impl Future<Output = Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError>> + Send;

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
