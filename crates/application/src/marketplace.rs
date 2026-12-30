//! Marketplace services (decision 0214).

use std::collections::BTreeMap;

use weft_domain::marketplace::{
    BackupKey, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceChange, ServiceStatus,
    ServiceTemplate, TemplateId, catalog_entries, catalog_entry,
};
use weft_domain::{BucketPlace, CronSchedule, ProjectSlug, ServerId, ServiceId, TeamId};
use weft_ports::{
    Buckets, Clock, EnvStore, Ids, MarketplaceStore, MarketplaceStoreError, MoveStore, ProjectStore, Sealer,
    ServerStore, SpreadStore, StorageStore, Tokens,
};

use crate::{BucketAccess, Storage, check_storage};

#[path = "marketplace_backups.rs"]
mod marketplace_backups;
#[path = "marketplace_deleting.rs"]
mod marketplace_deleting;
#[path = "marketplace_error.rs"]
mod marketplace_error;
#[path = "marketplace_placing.rs"]
mod marketplace_placing;
#[path = "marketplace_running.rs"]
mod marketplace_running;
#[path = "marketplace_schedule.rs"]
mod marketplace_schedule;
#[path = "marketplace_types.rs"]
mod marketplace_types;
#[path = "marketplace_wiring.rs"]
mod marketplace_wiring;
pub use marketplace_backups::{WorkDoes, WorkToRun};
pub use marketplace_deleting::{Deleted, GoneByItsLast, HowToDelete, LastBackup, LetGo, Lost};
pub use marketplace_error::{MarketplaceError, NoLastBackup};
pub use marketplace_placing::CannotRun;
pub use marketplace_running::{HeardOfServices, SaidOfService, ServerServices, ServiceToRun, WordOnService};
pub use marketplace_schedule::BackupTurn;
pub use marketplace_types::{BackupBucket, CatalogItem, ConfigureBackup, GivenBucket, ShownService};
pub use marketplace_wiring::Rewired;

/// Ports the marketplace use cases need.
#[derive(Debug)]
pub struct Marketplace<'a, M, P, E, S, B, X: ?Sized, C: ?Sized, I: ?Sized, T: ?Sized> {
    pub services: &'a M,
    pub projects: &'a P,
    pub env: &'a E,
    /// The team's servers, and what is on them: a service goes where it has room, and is as current as its server's last call.
    pub servers: &'a S,
    /// The team's own bucket, for the services that are backed up to it.
    pub storage: &'a B,
    pub sealer: &'a X,
    pub clock: &'a C,
    pub ids: &'a I,
    /// Where a service's password comes from: an id is unique, and no secret.
    pub tokens: &'a T,
}

/// Marketplace wired with the platform's sealer, clock, ids and tokens (control plane and tests).
pub type TeamMarketplace<'a, M, P, E, S, B> =
    Marketplace<'a, M, P, E, S, B, dyn Sealer, dyn Clock, dyn Ids, dyn Tokens>;

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    S: ServerStore + MoveStore + SpreadStore,
    B: StorageStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    pub fn catalog(&self) -> Vec<CatalogItem> {
        catalog_entries().iter().map(CatalogItem::from).collect()
    }

    pub async fn show(&self, team: &TeamId, name: &str) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?;
        self.shown(team, service).await
    }

    /// Puts a service of `template` on `server`, one of the team's, or where none is named on the one with the most room.
    pub async fn provision(
        &self,
        team: &TeamId,
        template: &str,
        name: &str,
        _config: BTreeMap<String, String>,
        server: Option<&str>,
    ) -> Result<ShownService, MarketplaceError> {
        let template_id = TemplateId::parse(template)?;
        let entry = catalog_entry(&template_id)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(template.to_owned()))?;
        if !entry.can_be_provisioned() {
            return Err(MarketplaceError::ComingSoon(template.to_owned()));
        }
        self.provision_entry(team, entry, MarketplaceName::parse(name)?, server).await
    }

    /// A service of `entry` that is on no server yet, its password made here. It keeps the image and the memory `entry` has
    /// now, whatever a later release's catalog says.
    fn begun(
        &self,
        team: &TeamId,
        entry: &ServiceTemplate,
        name: MarketplaceName,
    ) -> Result<MarketplaceService, MarketplaceError> {
        let runtime = entry.runtime.as_ref();
        let id = ServiceId::parse(&self.ids.next("svc")).map_err(unavailable)?;
        let sealed_password = self.sealer.seal(&self.tokens.issue(), &password_context(&id));
        Ok(MarketplaceService {
            id,
            team: team.clone(),
            name,
            template: entry.id.clone(),
            status: ServiceStatus::Provisioning,
            server: None,
            image: runtime.map(|runtime| runtime.image.to_owned()),
            memory_mb: runtime.map(|runtime| runtime.limits.memory_mb),
            // Its server says it, once it listens: one without a port never ran (`never_ran`).
            port: None,
            work: None,
            sealed_password,
            links: Default::default(),
            created_at: self.clock.now(),
            detail: None,
        })
    }

    /// Checks the bucket with the key that opens it, as a team's own is (decision 0046), and has the service's backups go
    /// there. A check that fails keeps nothing, and says which permission the key lacks. Of the team's own bucket only the
    /// place is kept, never its key.
    pub async fn configure_backup(
        &self,
        buckets: &impl Buckets,
        team: &TeamId,
        name: &str,
        input: ConfigureBackup,
    ) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?;
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !entry.backup.byo_s3 {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        let teams = matches!(input.bucket, BackupBucket::Teams);
        let BucketAccess { place, access_key, secret } = match input.bucket {
            BackupBucket::Teams => {
                let its = Storage { team, store: self.storage, sealer: self.sealer, clock: self.clock };
                its.access().await?.ok_or(MarketplaceError::NoTeamBucket)?
            }
            BackupBucket::Given(given) => given.access()?,
        };
        let schedule = input.schedule.as_deref().map(str::trim).filter(|schedule| !schedule.is_empty());
        let schedule = schedule.map(CronSchedule::parse).transpose()?;
        let bucket =
            buckets.open(team, &place, &access_key, &secret).map_err(MarketplaceError::Unaddressable)?;
        check_storage(&bucket, self.clock).await?;
        let seal = |secret: &str, access_key: &str| {
            self.sealer.seal(secret, &backup_secret_context(&service.id, team, &place, access_key))
        };
        let key = if teams {
            BackupKey::Teams { sealed_nothing: seal("", "") }
        } else {
            BackupKey::Own { sealed_secret: seal(&secret, &access_key), access_key }
        };
        self.services
            .set_backup_config(MarketplaceBackupConfig {
                service: service.id.clone(),
                team: team.clone(),
                place,
                key,
                schedule,
                connected_at: self.clock.now(),
            })
            .await?;
        self.shown(team, service).await
    }

    pub async fn mark_running(
        &self,
        team: &TeamId,
        name: &str,
        server: ServerId,
        port: u16,
    ) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?.id;
        let changed = self
            .services
            .change(team, &service, &server, ServiceChange::Started { port })
            .await
            .map_err(|error| not_now(name, error))?
            .ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        self.shown(team, changed).await
    }

    /// The service as it stands now, work past its end over.
    async fn require(&self, team: &TeamId, name: &str) -> Result<MarketplaceService, MarketplaceError> {
        let parsed = MarketplaceName::parse(name)?;
        let found = self.services.find(team, &parsed).await?;
        let mut service = found.ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        service.settle(self.clock.now());
        Ok(service)
    }

    async fn project(&self, team: &TeamId, name: &str) -> Result<weft_domain::Project, MarketplaceError> {
        let slug = ProjectSlug::parse(name).map_err(|_| MarketplaceError::NoProject(name.to_owned()))?;
        self.projects
            .find(team, &slug)
            .await
            .map_err(unavailable)?
            .ok_or_else(|| MarketplaceError::NoProject(name.to_owned()))
    }
}
pub fn password_context(service: &ServiceId) -> String {
    format!("marketplace-password/{service}")
}

/// What a backup bucket's secret is sealed to: its service and team, and the bucket and key it opens, as a team's own
/// bucket's is, so a secret moved beside another endpoint does not open and is never used there.
pub fn backup_secret_context(
    service: &ServiceId,
    team: &TeamId,
    place: &BucketPlace,
    access_key: &str,
) -> String {
    format!("marketplace-backup/{service}/{team}/{}/{}/{access_key}", place.endpoint, place.bucket)
}

/// A store's word on the service `name`, said of it by name.
fn not_now(name: &str, error: MarketplaceStoreError) -> MarketplaceError {
    match error {
        MarketplaceStoreError::NotNow(status) => MarketplaceError::NotNow { name: name.to_owned(), status },
        other => other.into(),
    }
}

fn unavailable(error: impl std::fmt::Display) -> MarketplaceError {
    MarketplaceError::Unavailable(error.to_string())
}

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
