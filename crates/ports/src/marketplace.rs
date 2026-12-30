//! Where a team's marketplace services are kept (decision 0214): instances, project links, BYO-S3 backup
//! config, and backup records.

use std::future::Future;

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::marketplace::{
    BackupRecord, BackupsTo, Deletion, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, NewWork, PortTaken, ServiceChange, ServiceStatus, TemplateId, WorkEnd,
};
use weft_domain::{
    BackupId, EnvName, EnvTarget, ProjectId, ServerId, ServiceId, ServiceWorkId, Standing, TeamId, Timestamp,
};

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
    /// A link never leads the names of two services to one of them.
    #[error("the project reaches {} on port {} in {} already", .0.by, .0.port, .0.target)]
    PortTaken(PortTaken),
    #[error("the team has no such project")]
    NoProject,
    /// Another team's is answered as one there is not.
    #[error("the team has no such server")]
    NoServer,
    #[error("the server is {}", .0.as_str())]
    ServerStands(Standing),
    #[error("the server runs no marketplace services")]
    RunsNoServices,
    #[error("the server has no room for the service's memory")]
    NoRoom,
    /// Where the service stands does not let it (`TRANSITIONS`).
    #[error("the service is {0}")]
    NotNow(ServiceStatus),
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

/// Which services a delete may remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deletes {
    Any,
    /// Only one that no app can have written to (`MarketplaceService::never_ran`).
    NeverRan,
}

/// What a backup or a restore that ended left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finished {
    /// The service, as it stands after it.
    There(Box<MarketplaceService>),
    /// It was the service's last backup, and it is complete: the service is gone. Where variables went, as `delete` answers,
    /// and what was said when the delete was asked for.
    Deleted { taken: BTreeSet<MarketplaceLink>, deletion: Deletion },
}

/// A team's marketplace services and their backups.
///
/// - `of_team` / `find` / `find_id` read instances with their links.
/// - `create` refuses a duplicate name and a team past `MAX_SERVICES`, under one lock.
///   - One given a server is written only while that server is the team's (`NoServer`), stands active (`ServerStands`), runs
///     services (`RunsNoServices`) and has room for its memory (`NoRoom`), in one step with every other change to what is
///     taken there (`specs/tla/Placement.tla`, `specs/tla/Moves.tla`). A server that has not said its memory has any room.
///   - What a service holds counts wherever a server's room is judged (`ServerStore::place`), until it is deleted.
/// - `change` applies what `server` says of a service (`ServiceChange`) while holding the row, and touches no link. What the
///   service's status does not let it do is refused (`NotNow`) and changes nothing.
///   - The service is named by its id, so a late word on a deleted one does not land on the next of its name. It answers
///     `None`, and writes nothing, when the team has no such service, and when that is on another server.
/// - `link`, `unlink` and `delete` change links and the variables they wrote in one step, all or nothing, holding the
///   service, so what stops halfway leaves neither a link without its variables nor variables no service answers for.
///   - `link` writes a variable only where the project has none; the service's own stays as it is. One the team set, or
///     another service wrote, refuses the whole link (`VariableTaken`), as does a project that is gone (`NoProject`).
///   - `link` is refused where no variable is in the way but another service on its port is linked in one of the
///     environments (`MarketplaceService::port_taken`), also when both are linked at once (`specs/tla/ServiceLinks.tla`).
///   - `unlink` and `delete` take away only what this service wrote: a value set by hand since stays.
///   - `delete` answers where variables went, `None` when the team has no such service.
///   - `delete` of a service that `Deletes` leaves out is refused with where it stands (`NotNow`), read as the row is held:
///     one that starts at the same moment stays.
///   - `delete` remembers the service for its server in the same step (`GoneServices`), and its name is free at once.
///   - `delete` keeps the records of the service's dumps, the newest `MAX_BACKUPS_OF_DELETED` of all the team deleted.
/// - `begin` and `finish` are `MarketplaceService`'s own, on the row while it is held: one backup or restore at a time, work
///   past its end over first (`settle`), a backup's record written, or ended, with the service's status or not at all.
///   - `finish` answers `None` and changes nothing of a word that comes too late.
///   - `finish` with a complete `NewWork::LastBackup` keeps its record and deletes the service in one step, all that
///     `delete` does. However else that backup ends, whichever call ends it, the service stays and waits no more.
///   - what `begin` said of a delete counts for that work alone: what an older release left of it, which ends work and
///     knows of none, never deletes the service at the end of another.
///   - a record that ends leaves the newest `MAX_BACKUPS_KEPT` dumps, and `MAX_FAILURES_KEPT` failures, of its service.
///   - a backup its schedule began that ends failed, and a last one however it ends, is told in the team's activity log in
///     the step that ends it, whichever call that is (`BackupRecord::entry`): the log is in the same store.
/// - Backup config is one row per service. `backups` are a service's own, and `backups_of_deleted` those left by services
///   of a template the team has deleted, both newest first.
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
        service: &ServiceId,
        server: &ServerId,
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
        which: Deletes,
    ) -> impl Future<Output = Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError>> + Send;

    /// Keeps `config` in place of the service's last. One said for another team than the service's is not kept.
    fn set_backup_config(
        &self,
        config: MarketplaceBackupConfig,
    ) -> impl Future<Output = Result<(), MarketplaceStoreError>> + Send;

    fn backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> impl Future<Output = Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError>> + Send;

    /// Where the backups go of each of `team`'s services that has a bucket for them (for list without N+1).
    fn backups_to(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<BTreeMap<ServiceId, BackupsTo>, MarketplaceStoreError>> + Send;

    fn clear_backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> impl Future<Output = Result<bool, MarketplaceStoreError>> + Send;

    fn begin(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: ServiceWorkId,
        work: NewWork,
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<MarketplaceService>, MarketplaceStoreError>> + Send;

    fn finish(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: &ServiceWorkId,
        end: WorkEnd,
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<Finished>, MarketplaceStoreError>> + Send;

    fn backups(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> impl Future<Output = Result<Vec<BackupRecord>, MarketplaceStoreError>> + Send;

    fn backups_of_deleted(
        &self,
        team: &TeamId,
        template: &TemplateId,
    ) -> impl Future<Output = Result<Vec<BackupRecord>, MarketplaceStoreError>> + Send;

    fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> impl Future<Output = Result<Option<BackupRecord>, MarketplaceStoreError>> + Send;
}

/// The deleted services whose server has not said yet that nothing of them is left there (`specs/tla/ServiceRuns.tla`): the
/// only ones whose data a server removes.
///
/// - `MarketplaceStore::delete` puts one here in the step that deletes it, whatever its status was: its server may have been
///   told of it a moment before. One without a server is not put here, nor one whose server is retired.
/// - `to_remove` are those `server` has to remove, by id.
/// - `removed` forgets one at the word of its own `server`, and says whether it did. Any other server's changes nothing.
/// - `ServerStore::retire` forgets all of a server's in the step that retires it: it may never answer again.
pub trait GoneServices: MarketplaceStore {
    fn to_remove(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> impl Future<Output = Result<Vec<ServiceId>, MarketplaceStoreError>> + Send;

    fn removed(
        &self,
        team: &TeamId,
        server: &ServerId,
        service: &ServiceId,
    ) -> impl Future<Output = Result<bool, MarketplaceStoreError>> + Send;
}

/// The services that are backed up by themselves (`specs/tla/ServiceOps.tla`), by any control plane that looks.
///
/// - `due` are those, every team's, whose schedule is due at `now` or whose work is past its end, for `take_turn` to be asked
///   of each.
/// - `take_turn` is `MarketplaceService::take_turn` on the row while it is held. Work past its end is over first; then
///   whether the service is due is read again, and moved on in the step that begins the backup it answers with.
/// - A schedule counts from the `connected_at` of the config that brought it. One given again as it was goes on as it did.
pub trait ScheduledBackups: MarketplaceStore {
    fn due(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<Vec<(TeamId, MarketplaceName)>, MarketplaceStoreError>> + Send;

    fn take_turn(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        ids: (ServiceWorkId, BackupId),
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<BackupRecord>, MarketplaceStoreError>> + Send;
}
