//! Backups of a marketplace service, and restores into one (decision 0214): asked for by a person, run by the service's
//! server, one at a time (`specs/tla/ServiceOps.tla`).

use weft_domain::marketplace::{
    BackupRecord, BackupState, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, NewWork,
    ServiceTemplate, WorkEnd, catalog_entry,
};
use weft_domain::{BackupId, ServiceWorkId, TeamId};
use weft_ports::{Clock, EnvStore, Ids, MarketplaceStore, ProjectStore, Sealer, Tokens};

use super::{Marketplace, MarketplaceError, ShownService, not_now, unavailable};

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
    pub async fn backup(&self, team: &TeamId, name: &str) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        let config = self.backed_up(team, &service, |template| template.backup.byo_s3).await?;
        let id = BackupId::parse(&self.ids.next("bak")).map_err(unavailable)?;
        let record = BackupRecord {
            object_key: format!("marketplace/{team}/{}/{id}.dump", service.name),
            id,
            service: service.id,
            service_name: service.name.clone(),
            template: service.template,
            team: team.clone(),
            place: config.place,
            state: BackupState::Pending,
            created_at: self.clock.now(),
        };
        self.begin(team, &service.name, NewWork::Backup(Box::new(record.clone()))).await?;
        Ok(record)
    }

    /// Restores a backup into the service: one of its own, or one a service the team deleted left, of the same template
    /// and in the bucket this one's backups go to.
    pub async fn restore(
        &self,
        team: &TeamId,
        name: &str,
        backup: &str,
    ) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        let config = self.backed_up(team, &service, |template| template.backup.restore).await?;
        let none = || MarketplaceError::NoBackupRecord(backup.to_owned());
        let id = BackupId::parse(backup).map_err(|_| none())?;
        let record = self.services.find_backup(team, &id).await?.ok_or_else(none)?;
        if record.service != service.id && self.services.find_id(team, &record.service).await?.is_some() {
            let (backup, of) = (backup.to_owned(), record.service_name);
            return Err(MarketplaceError::BackupOfAnother { backup, of });
        }
        record
            .restores_into(&service.template, &config.place)
            .map_err(|why| MarketplaceError::CannotRestore { backup: backup.to_owned(), why })?;
        self.begin(team, &service.name, NewWork::Restore(id)).await?;
        Ok(record)
    }

    /// The service's own backups, then those services of its template the team has deleted left, each newest first.
    pub async fn list_backups(
        &self,
        team: &TeamId,
        name: &str,
    ) -> Result<Vec<BackupRecord>, MarketplaceError> {
        let parsed = MarketplaceName::parse(name)?;
        let found = self.services.find(team, &parsed).await?;
        let mut service = found.ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        let mut backups = self.services.backups(team, &service.id).await?;
        if let Some((over, state)) = service.settle(self.clock.now())
            && let Some(record) = backups.iter_mut().find(|record| record.id == over)
        {
            record.state = state;
        }
        backups.extend(self.services.backups_of_deleted(team, &service.template).await?);
        Ok(backups)
    }

    /// What the service's server says of a backup or a restore it was given; `None` when that one is over already, and
    /// what it says changes nothing.
    pub async fn work_ended(
        &self,
        team: &TeamId,
        name: &str,
        id: &ServiceWorkId,
        end: WorkEnd,
    ) -> Result<Option<ShownService>, MarketplaceError> {
        let service = MarketplaceName::parse(name)?;
        match self.services.finish(team, &service, id, end, self.clock.now()).await? {
            Some(service) => self.shown(team, service).await.map(Some),
            None => Ok(None),
        }
    }

    async fn begin(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        work: NewWork,
    ) -> Result<MarketplaceService, MarketplaceError> {
        let id = ServiceWorkId::parse(&self.ids.next("wrk")).map_err(unavailable)?;
        let begun = self.services.begin(team, name, id, work, self.clock.now()).await;
        let begun = begun.map_err(|error| not_now(name.as_str(), error))?;
        begun.ok_or_else(|| MarketplaceError::NoService(name.to_string()))
    }

    /// Where the service's backups go, for a template that `can` and a service that was given a bucket.
    async fn backed_up(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        can: impl Fn(&ServiceTemplate) -> bool,
    ) -> Result<MarketplaceBackupConfig, MarketplaceError> {
        let template = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !can(template) {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        let config = self.services.backup_config(team, &service.id).await?;
        config.ok_or_else(|| MarketplaceError::BackupNotConfigured(service.name.to_string()))
    }
}
