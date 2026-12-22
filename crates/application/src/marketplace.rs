//! Marketplace services (decision 0214).

use std::collections::BTreeMap;

use weft_domain::marketplace::{
    MarketplaceBackupConfig, MarketplaceName, MarketplaceService, ServiceChange, ServiceStatus,
    ServiceTemplate, TemplateId, TemplateStatus, catalog_entries, catalog_entry,
};
use weft_domain::{BucketPlace, CronSchedule, ProjectSlug, ServerId, ServiceId, TeamId, check_bucket_keys};
use weft_ports::{
    Buckets, Clock, EnvStore, Ids, MarketplaceStore, MarketplaceStoreError, ProjectStore, Sealer, Tokens,
};

use crate::check_storage;

#[path = "marketplace_backups.rs"]
mod marketplace_backups;
#[path = "marketplace_error.rs"]
mod marketplace_error;
#[path = "marketplace_types.rs"]
mod marketplace_types;
#[path = "marketplace_wiring.rs"]
mod marketplace_wiring;
pub use marketplace_error::MarketplaceError;
pub use marketplace_types::{CatalogItem, ConfigureBackup, ShownService};
pub use marketplace_wiring::Rewired;

/// Ports the marketplace use cases need.
#[derive(Debug)]
pub struct Marketplace<'a, M, P, E, X: ?Sized, C: ?Sized, I: ?Sized, T: ?Sized> {
    pub services: &'a M,
    pub projects: &'a P,
    pub env: &'a E,
    pub sealer: &'a X,
    pub clock: &'a C,
    pub ids: &'a I,
    /// Where a service's password comes from: an id is unique, and no secret.
    pub tokens: &'a T,
}

/// Marketplace wired with the platform's sealer, clock, ids and tokens (control plane and tests).
pub type TeamMarketplace<'a, M, P, E> = Marketplace<'a, M, P, E, dyn Sealer, dyn Clock, dyn Ids, dyn Tokens>;

impl<M, P, E, X, C, I, T> Marketplace<'_, M, P, E, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    pub fn catalog(&self) -> Vec<CatalogItem> {
        catalog_entries().iter().map(CatalogItem::from).collect()
    }

    pub async fn list(&self, team: &TeamId) -> Result<Vec<ShownService>, MarketplaceError> {
        let services = self.services.of_team(team).await?;
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let backed = self.services.backup_configured_ids(team).await?;
        let now = self.clock.now();
        Ok(services
            .into_iter()
            .map(|mut service| {
                service.settle(now);
                let has_backup_config = backed.contains(&service.id);
                Self::shown_with(&projects, service, has_backup_config)
            })
            .collect())
    }

    pub async fn show(&self, team: &TeamId, name: &str) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?;
        self.shown(team, service).await
    }

    pub async fn provision(
        &self,
        team: &TeamId,
        template: &str,
        name: &str,
        _config: BTreeMap<String, String>,
        server: Option<ServerId>,
    ) -> Result<ShownService, MarketplaceError> {
        let template_id = TemplateId::parse(template)?;
        let entry = catalog_entry(&template_id)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(template.to_owned()))?;
        if entry.status != TemplateStatus::Available {
            return Err(MarketplaceError::ComingSoon(template.to_owned()));
        }
        let service = self.begun(team, entry, MarketplaceName::parse(name)?, server)?;
        self.services.create(service.clone()).await?;
        self.shown(team, service).await
    }

    /// A service of `entry` that no server runs yet, its password made here.
    fn begun(
        &self,
        team: &TeamId,
        entry: &ServiceTemplate,
        name: MarketplaceName,
        server: Option<ServerId>,
    ) -> Result<MarketplaceService, MarketplaceError> {
        let id = ServiceId::parse(&self.ids.next("svc")).map_err(unavailable)?;
        let sealed_password = self.sealer.seal(&self.tokens.issue(), &password_context(&id));
        Ok(MarketplaceService {
            id,
            team: team.clone(),
            name,
            template: entry.id.clone(),
            status: ServiceStatus::Provisioning,
            server,
            port: entry.runtime.as_ref().map(|r| r.port),
            work: None,
            sealed_password,
            links: Default::default(),
            created_at: self.clock.now(),
            detail: None,
        })
    }

    /// Checks the bucket with the key it was given, as a team's own is (decision 0046), and has the service's backups go
    /// there. A check that fails keeps nothing, and says which permission the key lacks.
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
        check_bucket_keys(&input.access_key, &input.secret)?;
        let place =
            BucketPlace::parse(&input.endpoint, &input.region, &input.bucket, input.prefix.as_deref())?;
        let schedule = input.schedule.as_deref().map(str::trim).filter(|schedule| !schedule.is_empty());
        let schedule = schedule.map(CronSchedule::parse).transpose()?;
        let (access_key, secret) = (input.access_key.trim(), input.secret.trim());
        let bucket = buckets.open(&place, access_key, secret).map_err(MarketplaceError::Unaddressable)?;
        check_storage(&bucket, self.clock).await?;
        let context = backup_secret_context(&service.id, team, &place, access_key);
        let sealed_secret = self.sealer.seal(secret, &context);
        self.services
            .set_backup_config(MarketplaceBackupConfig {
                service: service.id.clone(),
                team: team.clone(),
                place,
                access_key: access_key.to_owned(),
                sealed_secret,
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
        let changed = self
            .services
            .change(team, &MarketplaceName::parse(name)?, ServiceChange::Started { server, port })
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
