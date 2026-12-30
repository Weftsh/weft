//! Deleting a service (decision 0214). One that cannot be backed up goes only when somebody says so, and whoever does is
//! told what is lost.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use weft_domain::marketplace::{
    BackupState, MarketplaceLink, MarketplaceService, ServiceStatus, catalog_entry,
};
use weft_domain::{EnvTarget, Project, ProjectId, TeamId, Timestamp};
use weft_ports::{
    Clock, EnvStore, Ids, MarketplaceStore, MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore, Tokens,
};

use super::marketplace_wiring::link_to;
use super::{Marketplace, MarketplaceError, NoLastBackup, unavailable};

/// What a delete took away, or would.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    /// The projects it was linked to, and the environments of each whose variables are not as they were.
    pub projects: Vec<(Project, BTreeSet<EnvTarget>)>,
    /// What is lost, for whoever said to delete it without a backup; `None` where nothing is.
    pub loses: Option<Lost>,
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

/// Whether no app can ever have written to it: only a server that says it runs gives a service its port.
fn never_ran(service: &MarketplaceService) -> bool {
    match service.status {
        ServiceStatus::Provisioning => true,
        ServiceStatus::Failed => service.port.is_none(),
        ServiceStatus::Running
        | ServiceStatus::BackingUp
        | ServiceStatus::Restoring
        | ServiceStatus::Stopped => false,
    }
}

/// Refuses a service that failed before it ever ran. A restore into one would leave it running and without a port, and
/// failed again it would be taken for one that never ran.
pub(super) fn did_not_fail_to_start(service: &MarketplaceService) -> Result<(), MarketplaceError> {
    if service.status == ServiceStatus::Failed && never_ran(service) {
        return Err(MarketplaceError::NeverRan(service.name.clone()));
    }
    Ok(())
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
    /// Deletes the service, and takes its variables out of every project it is linked to. `None` when the team has no such
    /// service. Refused where it cannot be backed up, unless `without_backup` says to delete it all the same.
    pub async fn delete(
        &self,
        team: &TeamId,
        name: &str,
        without_backup: bool,
        dry_run: bool,
    ) -> Result<Option<Deleted>, MarketplaceError> {
        let service = match self.require(team, name).await {
            Err(MarketplaceError::NoService(_)) => return Ok(None),
            found => found?,
        };
        let loses = self.loses(team, &service, without_backup).await?;
        let taken: BTreeSet<MarketplaceLink> = if dry_run {
            let mut would = BTreeSet::new();
            for project in service.links.iter().map(|link| &link.project).collect::<BTreeSet<_>>() {
                let written = self.written_by(&service.id, project).await?;
                would.extend(written.into_iter().map(|target| link_to(project, target)));
            }
            would
        } else {
            let Some(taken) = self.services.delete(team, &service.name).await? else { return Ok(None) };
            taken
        };
        let mut changed: BTreeMap<ProjectId, BTreeSet<EnvTarget>> = BTreeMap::new();
        for link in taken {
            changed.entry(link.project).or_default().insert(link.target);
        }
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let of = |project: Project| changed.remove(&project.id).map(|targets| (project, targets));
        Ok(Some(Deleted { projects: projects.into_iter().filter_map(of).collect(), loses }))
    }

    /// What is lost with `service`, for whoever said `without_backup`; the refusal, which says it too, where nobody did and it
    /// cannot be backed up.
    async fn loses(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
        without_backup: bool,
    ) -> Result<Option<Lost>, MarketplaceError> {
        if never_ran(service) {
            return Ok(None);
        }
        let why = if without_backup { None } else { self.no_last_backup(team, service).await? };
        if !without_backup && why.is_none() {
            return Ok(None);
        }
        // Its own alone, and not those that deleted services of its template left.
        let own = self.services.backups(team, &service.id).await?;
        let complete = own.iter().filter(|backup| matches!(backup.state, BackupState::Complete { .. }));
        let lost = Lost { newest_begun: complete.map(|backup| backup.created_at).max() };
        match why {
            Some(why) => Err(MarketplaceError::CannotBackUp { name: service.name.clone(), why, lost }),
            None => Ok(Some(lost)),
        }
    }

    /// Why no last backup can be taken of `service`, which has run; `None` where one can.
    async fn no_last_backup(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<Option<NoLastBackup>, MarketplaceError> {
        if !catalog_entry(&service.template).is_some_and(|template| template.backup.byo_s3) {
            return Ok(Some(NoLastBackup::NotOfItsApp));
        }
        if self.services.backup_config(team, &service.id).await?.is_none() {
            return Ok(Some(NoLastBackup::NoBucket));
        }
        Ok(match service.status {
            ServiceStatus::Provisioning | ServiceStatus::Running => None,
            ServiceStatus::BackingUp => Some(NoLastBackup::BackingUp),
            ServiceStatus::Restoring => Some(NoLastBackup::Restoring),
            ServiceStatus::Stopped => Some(NoLastBackup::Stopped),
            ServiceStatus::Failed => Some(NoLastBackup::Failed),
        })
    }
}
