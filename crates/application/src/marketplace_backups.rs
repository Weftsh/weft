//! Backups of a marketplace service, and restores into one (decision 0214): asked for by a person, run by the service's
//! server, one at a time (`specs/tla/ServiceOps.tla`), which is told of it with the bucket's key (`WorkToRun`).

use std::fmt;

use weft_domain::marketplace::{
    BackupRecord, BackupState, Dump, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, NewWork,
    Pattern, RestoreBy, ServiceStatus, ServiceTemplate, ServiceWork, WorkEnd, catalog_entry,
};
use weft_domain::{BackupId, BucketPlace, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{
    Clock, EnvStore, Ids, MarketplaceStore, MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, Tokens,
};

use super::marketplace_deleting::did_not_fail_to_start;
use super::{Marketplace, MarketplaceError, backup_secret_context, not_now, unavailable};

/// The backup or restore in hand, as the service's server is to run it: with its bucket's key opened.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkToRun {
    pub id: ServiceWorkId,
    pub until: Timestamp,
    /// What a restore's object has to be, and `None` for a backup.
    pub restores: Option<Dump>,
    /// The template's, with `{path}` where the server puts the dump.
    pub command: Vec<String>,
    pub object: String,
    pub place: BucketPlace,
    pub access_key: String,
    pub secret: String,
}

/// Without its bucket's key.
impl fmt::Debug for WorkToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkToRun")
            .field("id", &self.id)
            .field("until", &self.until)
            .field("restores", &self.restores)
            .field("object", &self.object)
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

impl<M, P, E, S, X, C, I, T> Marketplace<'_, M, P, E, S, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    S: ServerStore + MoveStore + SpreadStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    pub async fn backup(&self, team: &TeamId, name: &str) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        did_not_fail_to_start(&service)?;
        let config = self.backed_up(team, &service, |template| template.backup.byo_s3).await?;
        let id = BackupId::parse(&self.ids.next("bak")).map_err(unavailable)?;
        let record = service.new_backup(id, config.place, self.clock.now());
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
        did_not_fail_to_start(&service)?;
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

impl<M, P, E, S, X, C, I, T> Marketplace<'_, M, P, E, S, X, C, I, T>
where
    M: MarketplaceStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: ?Sized,
    T: ?Sized,
{
    /// How a backup or a restore ended, with the service as that leaves it; `None` when that one is over already, and this
    /// changes nothing.
    pub async fn work_ended(
        &self,
        team: &TeamId,
        name: &str,
        id: &ServiceWorkId,
        end: WorkEnd,
    ) -> Result<Option<MarketplaceService>, MarketplaceError> {
        let service = MarketplaceName::parse(name)?;
        Ok(self.services.finish(team, &service, id, end, self.clock.now()).await?)
    }

    /// The work in hand on `service`, for its server; `None` past its end. One that cannot be handed out is ended here as
    /// failed, with why (`GiveUp` in the model): it would stay in hand until its end, and nobody would know the reason.
    pub(super) async fn work_to_run(
        &self,
        service: &MarketplaceService,
    ) -> Result<Option<WorkToRun>, MarketplaceError> {
        let (team, now) = (&service.team, self.clock.now());
        let Some(work) = service.work.as_ref().filter(|work| work.until > now) else { return Ok(None) };
        // Never by its id alone, which fails on a record that lacks a part: a list leaves that one out.
        let mut records = self.services.backups(team, &service.id).await?;
        if service.status == ServiceStatus::Restoring {
            records.extend(self.services.backups_of_deleted(team, &service.template).await?);
        }
        let record = records.into_iter().find(|record| record.id == work.backup);
        let config = self.services.backup_config(team, &service.id).await?;
        match self.handed_out(service, work, record, config) {
            Ok(work) => Ok(Some(work)),
            Err(why) => {
                self.work_ended(team, service.name.as_str(), &work.id, WorkEnd::Failed(why)).await?;
                Ok(None)
            }
        }
    }

    /// `work` with all that its server needs for it, or why it cannot be had. The key is that of the bucket the service's
    /// backups go to now, so the backup's own bucket has to be that one yet.
    fn handed_out(
        &self,
        service: &MarketplaceService,
        work: &ServiceWork,
        record: Option<BackupRecord>,
        config: Option<MarketplaceBackupConfig>,
    ) -> Result<WorkToRun, String> {
        let (backup, restoring) = (&work.backup, service.status == ServiceStatus::Restoring);
        let command =
            command(service, restoring).ok_or("Weft's catalog does not say how this service does it")?;
        let config = config.ok_or("the service has no bucket for its backups any more")?;
        let record = record.ok_or_else(|| {
            format!("the record of the backup {backup} is gone, or does not say its size and SHA-256")
        })?;
        if restoring {
            let can = record.restores_into(&service.template, &config.place);
            can.map_err(|why| format!("the backup {backup} cannot be restored: {why}"))?;
        } else if !record.is_in(&config.place) {
            return Err("the service's backups go to another bucket since it began".to_owned());
        }
        let context = backup_secret_context(&service.id, &service.team, &config.place, &config.access_key);
        let opened = self.sealer.open(&config.sealed_secret, &context);
        let secret = opened
            .map_err(|_| "the key of its bucket no longer opens: configure the service's backup again")?;
        Ok(WorkToRun {
            id: work.id.clone(),
            until: work.until,
            restores: match record.state {
                BackupState::Complete { dump, .. } if restoring => Some(dump),
                _ => None,
            },
            command,
            object: record.object_key,
            place: config.place,
            access_key: config.access_key,
            secret,
        })
    }
}

/// What the service's template runs in it to back it up, or to restore it.
fn command(service: &MarketplaceService, restores: bool) -> Option<Vec<String>> {
    let dumps = catalog_entry(&service.template)?.runtime.as_ref()?.dumps?;
    let words = match dumps.restore {
        _ if !restores => dumps.write,
        RestoreBy::Run(words) => words,
        RestoreBy::StartAnew { .. } => return None,
    };
    Some(words.iter().map(|Pattern(word)| (*word).to_owned()).collect())
}
