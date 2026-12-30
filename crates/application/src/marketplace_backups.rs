//! Backups of a marketplace service, and restores into one (decision 0214): asked for by a person, run by the service's
//! server, one at a time (`specs/tla/ServiceOps.tla`), which is told of it with the bucket's key (`WorkToRun`).

use std::fmt;

use weft_domain::marketplace::{
    BackupKey, BackupRecord, BackupState, Dump, Dumps, MarketplaceBackupConfig, MarketplaceName,
    MarketplaceService, NewWork, Pattern, RestoreBy, ServiceStatus, ServiceTemplate, ServiceWork, WorkEnd,
    catalog_entry, same_bucket,
};
use weft_domain::{BackupId, BucketPlace, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{
    Clock, EnvStore, Finished, Ids, MarketplaceStore, MoveStore, ProjectStore, Sealer, ServerStore,
    SpreadStore, StorageStore, Tokens,
};

use super::marketplace_deleting::did_not_fail_to_start;
use super::{Marketplace, MarketplaceError, backup_secret_context, not_now, unavailable};
use crate::storage::secret_context;

/// The backup or restore in hand, as the service's server is to run it: with its bucket's key opened.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkToRun {
    pub id: ServiceWorkId,
    pub until: Timestamp,
    pub does: WorkDoes,
    pub object: String,
    pub place: BucketPlace,
    pub access_key: String,
    pub secret: String,
}

/// What a backup or a restore is, as the service's template says it. `{path}` in a command is where the server puts the
/// dump, and what a restore's object has to be is beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkDoes {
    BackUp(Vec<String>),
    Restore(Vec<String>, Dump),
    /// It starts on an empty data folder with the dump at this path in its container.
    StartAnew(&'static str, Dump),
}

impl WorkDoes {
    pub(super) fn of(dumps: &Dumps, restores: Option<Dump>) -> Self {
        let words = |words: &[Pattern]| words.iter().map(|Pattern(word)| (*word).to_owned()).collect();
        match (restores, dumps.restore) {
            (None, _) => Self::BackUp(words(dumps.write)),
            (Some(dump), RestoreBy::Run(restore)) => Self::Restore(words(restore), dump),
            (Some(dump), RestoreBy::StartAnew { backup_at }) => Self::StartAnew(backup_at, dump),
        }
    }
}

/// Without its bucket's key.
impl fmt::Debug for WorkToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkToRun")
            .field("id", &self.id)
            .field("until", &self.until)
            .field("does", &self.does)
            .field("object", &self.object)
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

/// A service's bucket, and the key that opens it now, its secret sealed to `context`.
pub(super) struct SealedBucket {
    pub(super) place: BucketPlace,
    access_key: String,
    sealed_secret: Vec<u8>,
    context: String,
}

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
    pub async fn backup(&self, team: &TeamId, name: &str) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        did_not_fail_to_start(&service)?;
        let place = self.backed_up(team, &service, |template| template.backup.byo_s3).await?;
        let id = BackupId::parse(&self.ids.next("bak")).map_err(unavailable)?;
        let record = service.new_backup(id, place, self.clock.now());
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
        let place = self.backed_up(team, &service, |template| template.backup.restore).await?;
        let none = || MarketplaceError::NoBackupRecord(backup.to_owned());
        let id = BackupId::parse(backup).map_err(|_| none())?;
        let record = self.services.find_backup(team, &id).await?.ok_or_else(none)?;
        if record.service != service.id && self.services.find_id(team, &record.service).await?.is_some() {
            let (backup, of) = (backup.to_owned(), record.service_name);
            return Err(MarketplaceError::BackupOfAnother { backup, of });
        }
        record
            .restores_into(&service.template, &place)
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
        if let Some(ended) = service.settle(self.clock.now())
            && let Some(record) = backups.iter_mut().find(|record| record.id == ended.backup)
        {
            record.state = ended.state;
        }
        backups.extend(self.services.backups_of_deleted(team, &service.template).await?);
        Ok(backups)
    }

    pub(super) async fn begin(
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

    /// Where the service's backups go, for a template that `can` and a service that was given a bucket it still has.
    async fn backed_up(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        can: impl Fn(&ServiceTemplate) -> bool,
    ) -> Result<BucketPlace, MarketplaceError> {
        let template = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !can(template) {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        let config = self.services.backup_config(team, &service.id).await?;
        let config = config.ok_or_else(|| MarketplaceError::BackupNotConfigured(service.name.to_string()))?;
        Ok(self.bucket_of(config).await?.place)
    }
}

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: MarketplaceStore,
    B: StorageStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: ?Sized,
    T: ?Sized,
{
    /// The bucket `config` names with its key as it is now. The team's key is read where the team keeps it, so one it
    /// changed is the one used next; and where the team has another bucket by now, or none, there is nothing to open:
    /// what was to go to the one never goes to the other.
    pub(super) async fn bucket_of(
        &self,
        config: MarketplaceBackupConfig,
    ) -> Result<SealedBucket, MarketplaceError> {
        let MarketplaceBackupConfig { service, team, place, key, .. } = config;
        if let BackupKey::Own { access_key, sealed_secret } = key {
            let context = backup_secret_context(&service, &team, &place, &access_key);
            return Ok(SealedBucket { place, access_key, sealed_secret, context });
        }
        let its = self.storage.connection(&team).await.map_err(unavailable)?;
        let Some(its) = its.filter(|its| same_bucket(&its.place, &place)) else {
            return Err(MarketplaceError::BucketChanged(place));
        };
        let context = secret_context(&team, &its.place, &its.access_key);
        let (access_key, sealed_secret) = (its.access_key, its.sealed_secret);
        Ok(SealedBucket { place: its.place, access_key, sealed_secret, context })
    }

    /// How a backup or a restore ended, with what that leaves; `None` when that one is over already, and this
    /// changes nothing.
    pub async fn work_ended(
        &self,
        team: &TeamId,
        name: &str,
        id: &ServiceWorkId,
        end: WorkEnd,
    ) -> Result<Option<Finished>, MarketplaceError> {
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
        let bucket = match self.services.backup_config(team, &service.id).await? {
            Some(config) => match self.bucket_of(config).await {
                Err(changed @ MarketplaceError::BucketChanged(_)) => Err(changed.to_string()),
                bucket => Ok(bucket?),
            },
            None => Err("the service has no bucket for its backups any more".to_owned()),
        };
        match bucket.and_then(|bucket| self.handed_out(service, work, record, bucket)) {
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
        bucket: SealedBucket,
    ) -> Result<WorkToRun, String> {
        let (backup, restoring) = (&work.backup, service.status == ServiceStatus::Restoring);
        let dumps = catalog_entry(&service.template).and_then(|entry| entry.runtime.as_ref()?.dumps);
        let dumps = dumps.ok_or("Weft's catalog does not say how this service does it")?;
        let record = record.ok_or_else(|| {
            format!("the record of the backup {backup} is gone, or does not say its size and SHA-256")
        })?;
        if restoring {
            let can = record.restores_into(&service.template, &bucket.place);
            can.map_err(|why| format!("the backup {backup} cannot be restored: {why}"))?;
        } else if !record.is_in(&bucket.place) {
            return Err("the service's backups go to another bucket since it began".to_owned());
        }
        let opened = self.sealer.open(&bucket.sealed_secret, &bucket.context);
        let secret = opened
            .map_err(|_| "the key of its bucket no longer opens: configure the service's backup again")?;
        Ok(WorkToRun {
            id: work.id.clone(),
            until: work.until,
            does: WorkDoes::of(
                &dumps,
                match record.state {
                    BackupState::Complete { dump, .. } if restoring => Some(dump),
                    _ => None,
                },
            ),
            object: record.object_key,
            place: bucket.place,
            access_key: bucket.access_key,
            secret,
        })
    }
}
