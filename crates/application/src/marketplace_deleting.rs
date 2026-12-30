//! Deleting a service (decisions 0214 and 2165). One that has run is backed up one last time first, and goes in the step that
//! keeps that backup as complete (`specs/tla/ServiceOps.tla`). One that cannot be backed up goes only when somebody says so,
//! and whoever does is told what is lost.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use weft_domain::marketplace::{
    BackupRecord, BackupState, Deletion, MarketplaceLink, MarketplaceService, NewWork, ServiceStatus,
    catalog_entry,
};
use weft_domain::{BackupId, BucketPlace, Connection, EnvTarget, Project, ProjectId, TeamId, Timestamp};
use weft_ports::{
    Clock, Deletes, EnvStore, Ids, MarketplaceStore, MoveStore, ProjectStore, Sealer, ServerStore,
    SpreadStore, StorageStore, Tokens,
};

use super::marketplace_wiring::link_to;
use super::{Marketplace, MarketplaceError, NoLastBackup, not_now, unavailable};

/// How a service is asked to be deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HowToDelete {
    /// At once, whatever is lost with it.
    pub without_backup: bool,
    /// What runs in the projects it is linked to keeps the values it was built with.
    pub no_redeploy: bool,
    /// Only say what it would do.
    pub dry_run: bool,
}

/// Projects, and the environments of each whose variables are not as they were.
pub type LetGo = Vec<(Project, BTreeSet<EnvTarget>)>;

/// What a delete took away, or would, or the backup that comes first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Deleted {
    /// Those it was linked to. None of them while a last backup is under way, which changes nothing yet.
    pub projects: LetGo,
    /// What is lost, for whoever said to delete it without a backup; `None` where nothing is.
    pub loses: Option<Lost>,
    /// The backup that is taken first: the service is there until that is complete.
    pub first: Option<LastBackup>,
}

/// The backup after which a service goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastBackup {
    /// What a dry run says, which begins none: where it would go.
    Would(BucketPlace),
    Begun(BackupRecord),
    /// Begun by whoever asked before.
    UnderWay(BackupRecord),
}

/// A service that went with its last backup, whose projects are to be deployed again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoneByItsLast {
    pub service: String,
    pub projects: LetGo,
}

/// What is lost with a service that is deleted without a last backup: since when, by its newest complete one, or all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lost {
    newest_begun: Option<Timestamp>,
}

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(begun) = self.newest_begun else {
            return f.write_str("It has no complete backup, so all it holds is lost.");
        };
        // The minute it began in, never the next: that would say that more is kept than is.
        let minute = Timestamp::from_millis(begun.as_millis() / 60_000 * 60_000).to_the_minute();
        write!(f, "What was written since its newest complete backup, begun {minute}, is lost.")
    }
}

/// Refuses a service that failed before it ever ran. A restore into one would leave it running and without a port, and
/// failed again it would be taken for one that never ran.
pub(super) fn did_not_fail_to_start(service: &MarketplaceService) -> Result<(), MarketplaceError> {
    if service.status == ServiceStatus::Failed && service.never_ran() {
        return Err(MarketplaceError::NeverRan(service.name.clone()));
    }
    Ok(())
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
    /// Deletes the service, and takes its variables out of every project it is linked to. `None` when the team has no such
    /// service. One that has run is only backed up here: the word that its last backup is complete deletes it (`heard`).
    /// Refused where it cannot be backed up, unless `how` says to delete it all the same.
    pub async fn delete(
        &self,
        team: &TeamId,
        name: &str,
        how: HowToDelete,
    ) -> Result<Option<Deleted>, MarketplaceError> {
        let asked = async {
            let service = self.require(team, name).await?;
            if how.dry_run {
                self.would_delete(team, &service, how).await
            } else {
                self.goes(team, service, how).await
            }
        };
        match asked.await {
            Err(MarketplaceError::NoService(_)) => Ok(None),
            did => did.map(Some),
        }
    }

    pub(super) async fn goes(
        &self,
        team: &TeamId,
        mut service: MarketplaceService,
        how: HowToDelete,
    ) -> Result<Deleted, MarketplaceError> {
        if how.without_backup {
            let loses = self.loses(team, &service).await?;
            let projects = self.take_away(team, &service, Deletes::Any).await?;
            return Ok(Deleted { projects, loses, first: None });
        }
        if service.never_ran() {
            match self.take_away(team, &service, Deletes::NeverRan).await {
                // It started since it was read: what holds for one that has run holds for it.
                Err(MarketplaceError::NotNow { .. }) => {
                    service = self.require(team, service.name.as_str()).await?;
                }
                gone => return Ok(Deleted { projects: gone?, ..Deleted::default() }),
            }
        }
        let deletion = Deletion { redeploy: !how.no_redeploy };
        let first = Some(self.back_up_last(team, &service, deletion).await?);
        Ok(Deleted { first, ..Deleted::default() })
    }

    async fn would_delete(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        how: HowToDelete,
    ) -> Result<Deleted, MarketplaceError> {
        let loses = if how.without_backup { self.loses(team, service).await? } else { None };
        let first = if how.without_backup || service.never_ran() {
            None
        } else if let Some(record) = self.last_under_way(team, service).await? {
            Some(LastBackup::UnderWay(record))
        } else {
            Some(LastBackup::Would(self.bucket_for_the_last(team, service).await?))
        };
        let mut would = BTreeSet::new();
        for project in service.links.iter().map(|link| &link.project).collect::<BTreeSet<_>>() {
            let written = self.written_by(&service.id, project).await?;
            would.extend(written.into_iter().map(|target| link_to(project, target)));
        }
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        Ok(Deleted { projects: let_go(projects, would), loses, first })
    }

    async fn take_away(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        which: Deletes,
    ) -> Result<LetGo, MarketplaceError> {
        // Read first: once the service is gone, nothing says any more where its variables were.
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let name = &service.name;
        let taken = self.services.delete(team, name, which).await.map_err(|e| not_now(name.as_str(), e))?;
        Ok(let_go(projects, taken.ok_or_else(|| MarketplaceError::NoService(name.to_string()))?))
    }

    /// Begins the backup that `service` goes with, or finds the one an earlier delete began. That one goes on as it was
    /// asked for, `deletion` included. Any other backup under way is refused: it may have read the service before the last
    /// thing was written to it.
    async fn back_up_last(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        deletion: Deletion,
    ) -> Result<LastBackup, MarketplaceError> {
        if let Some(record) = self.last_under_way(team, service).await? {
            return Ok(LastBackup::UnderWay(record));
        }
        let place = self.bucket_for_the_last(team, service).await?;
        let id = BackupId::parse(&self.ids.next("bak")).map_err(unavailable)?;
        let record = service.new_backup(id, place, self.clock.now());
        let work = NewWork::LastBackup(Box::new(record.clone()), deletion);
        match self.begin(team, &service.name, work).await {
            // Somebody else's delete may have begun it since the service was read.
            Err(refused @ MarketplaceError::NotNow { .. }) => {
                let service = self.require(team, service.name.as_str()).await?;
                let theirs = self.last_under_way(team, &service).await?;
                theirs.map(LastBackup::UnderWay).ok_or(refused)
            }
            begun => begun.map(|_| LastBackup::Begun(record)),
        }
    }

    /// The last backup in hand on `service`, if a delete waits for one.
    async fn last_under_way(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<Option<BackupRecord>, MarketplaceError> {
        let Some(work) = service.work.as_ref().filter(|work| work.last.is_some()) else { return Ok(None) };
        let record = self.services.find_backup(team, &work.backup).await?;
        record
            .map(Some)
            .ok_or_else(|| unavailable(format!("the record of the backup {} is gone", work.backup)))
    }

    /// What is lost with `service` without a last backup; `None` for one that no app can have written to.
    async fn loses(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<Option<Lost>, MarketplaceError> {
        if service.never_ran() {
            return Ok(None);
        }
        // Its own alone, and not those that deleted services of its template left.
        let own = self.services.backups(team, &service.id).await?;
        let complete = own.iter().filter(|backup| matches!(backup.state, BackupState::Complete { .. }));
        Ok(Some(Lost { newest_begun: complete.map(|backup| backup.created_at).max() }))
    }

    /// Where a last backup of `service`, which has run, goes; the refusal, which says what is lost without one, where none
    /// can be taken.
    async fn bucket_for_the_last(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<BucketPlace, MarketplaceError> {
        let why = match self.can_back_up_last(team, service).await? {
            Ok(place) => return Ok(place),
            Err(why) => why,
        };
        let lost = self.loses(team, service).await?.unwrap_or(Lost { newest_begun: None });
        Err(MarketplaceError::CannotBackUp { name: service.name.clone(), why, lost })
    }

    async fn can_back_up_last(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<Result<BucketPlace, NoLastBackup>, MarketplaceError> {
        if !catalog_entry(&service.template).is_some_and(|template| template.backup.byo_s3) {
            return Ok(Err(NoLastBackup::NotOfItsApp));
        }
        let Some(config) = self.services.backup_config(team, &service.id).await? else {
            return Ok(Err(NoLastBackup::NoBucket));
        };
        let place = match self.bucket_of(config).await {
            Err(MarketplaceError::BucketChanged(_)) => return Ok(Err(NoLastBackup::BucketChanged)),
            bucket => bucket?.place,
        };
        // How it stands was said by its server, so what is offline comes before that.
        if let (Some(server), Some(since)) = (&service.server, self.server_called(team, service).await?)
            && Connection::by(since, self.clock.now()) == Connection::Offline
        {
            return Ok(Err(NoLastBackup::Offline { server: server.clone(), since }));
        }
        Ok(match service.status {
            ServiceStatus::Provisioning | ServiceStatus::Running => Ok(place),
            ServiceStatus::BackingUp => Err(NoLastBackup::BackingUp),
            ServiceStatus::Restoring => Err(NoLastBackup::Restoring),
            ServiceStatus::Stopped => Err(NoLastBackup::Stopped),
            ServiceStatus::Failed => Err(NoLastBackup::Failed),
        })
    }
}

/// Those of `projects` that variables were taken from, and out of which environments.
pub(super) fn let_go(projects: Vec<Project>, taken: BTreeSet<MarketplaceLink>) -> LetGo {
    let mut changed: BTreeMap<ProjectId, BTreeSet<EnvTarget>> = BTreeMap::new();
    for link in taken {
        changed.entry(link.project).or_default().insert(link.target);
    }
    let of = |project: Project| changed.remove(&project.id).map(|targets| (project, targets));
    projects.into_iter().filter_map(of).collect()
}
