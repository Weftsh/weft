//! Marketplace errors.

use weft_domain::marketplace::{
    CannotRestore, MarketplaceName, MarketplaceNameError, PortTaken, ServiceStatus, TemplateIdError,
};
use weft_domain::{
    BucketError, BucketPlace, CronError, EnvName, EnvTarget, ProjectSlug, ServerId, Timestamp,
};
use weft_ports::MarketplaceStoreError;

use super::marketplace_placing::{none_takes, not_on};
use super::{CannotRun, Lost};
use crate::env_vars::EnvVarError;
use crate::{StorageCheckError, StorageError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceError {
    #[error("{0}")]
    BadName(#[from] MarketplaceNameError),
    #[error("{0}")]
    BadTemplate(#[from] TemplateIdError),
    #[error("{0}")]
    Bucket(#[from] BucketError),
    #[error("the bucket cannot be addressed: {0}")]
    Unaddressable(String),
    #[error(transparent)]
    Check(#[from] StorageCheckError),
    #[error(transparent)]
    Schedule(#[from] CronError),
    #[error("the catalog has no template `{0}`")]
    UnknownTemplate(String),
    #[error("`{0}` is listed as coming soon: it cannot be provisioned yet")]
    ComingSoon(String),
    #[error("the team already has a marketplace service named {0}")]
    NameTaken(MarketplaceName),
    #[error("a team has at most {} marketplace services", weft_domain::marketplace::MAX_SERVICES)]
    TooMany,
    #[error(
        "the team has no server yet: connect one with `weft servers connect <host>`, then provision this again"
    )]
    NoServerYet,
    /// Another team's is answered as one there is not.
    #[error("the team has no server {0}: `weft servers list` shows those it has")]
    NoServer(String),
    /// The server that was named.
    #[error("{}", not_on(.server, .why))]
    CannotRunOn { server: ServerId, why: CannotRun },
    /// None was named, and this keeps each of the team's from it.
    #[error("{}", none_takes(.0))]
    NoneCanRunIt(Vec<(ServerId, CannotRun)>),
    #[error("the team has no marketplace service named {0}")]
    NoService(String),
    #[error("the team has no project named {0}")]
    NoProject(String),
    #[error("`{0}` is not an environment: use production, preview, or both")]
    BadTarget(String),
    #[error(
        "{project} has a {name} of its own in {target}, and a link never takes its place: to use the service's, take \
         yours out first with `weft env unset {project} {name}` (out of every environment), or link the other environment"
    )]
    VariableOfTheTeam { project: ProjectSlug, name: EnvName, target: EnvTarget },
    #[error(
        "{project} has its {name} in {target} from {service}: to use this service's, unlink that one first with `weft \
         marketplace unlink {service} {project}`"
    )]
    VariableOfAnother { project: ProjectSlug, name: EnvName, target: EnvTarget, service: MarketplaceName },
    #[error(
        "{project} reaches {} on port {} in {} already, and an app can reach only one service on a port: to link this \
         one, unlink that one first with `weft marketplace unlink {} {project}`",
        .taken.by, .taken.port, .taken.target, .taken.by
    )]
    PortOfAnother { project: ProjectSlug, taken: PortTaken },
    /// Its template exports no variable.
    #[error("there is nothing to link: people open it in a browser")]
    NothingToLink,
    #[error("BYO-S3 backup is not available for `{0}`")]
    NoBackup(String),
    #[error("configure BYO-S3 backup on `{0}` before backing up or restoring")]
    BackupNotConfigured(String),
    #[error(
        "the team has connected no bucket: connect one with `weft storage connect`, then configure this again"
    )]
    NoTeamBucket,
    #[error(transparent)]
    TeamBucket(#[from] StorageError),
    /// The team's own, which the service was pointed at.
    #[error(
        "the team's bucket changed: the service's backups go to {}, which the team has connected no longer. Point them \
         at a bucket again with `weft marketplace backup-config`",
        named(.0)
    )]
    BucketChanged(BucketPlace),
    #[error("the team has no backup `{0}`")]
    NoBackupRecord(String),
    #[error("backup `{backup}` is of {of}, which the team still has: restore it into {of}")]
    BackupOfAnother { backup: String, of: MarketplaceName },
    #[error("backup `{backup}` cannot be restored into this service: {why}")]
    CannotRestore { backup: String, why: CannotRestore },
    #[error("{name} {}", stands(.status))]
    NotNow { name: String, status: ServiceStatus },
    #[error("{0} never ran: delete it with `weft marketplace delete {0}`, and provision it again")]
    NeverRan(MarketplaceName),
    #[error(
        "{name} is not deleted, as it cannot be backed up first: {why}. To delete it all the same: `weft marketplace \
         delete {name} --without-backup`. {lost}"
    )]
    CannotBackUp { name: MarketplaceName, why: NoLastBackup, lost: Lost },
    #[error("{0}")]
    Env(#[from] EnvVarError),
    #[error("the service password does not open: was WEFT_SECRET_KEY changed?")]
    Sealed,
    #[error("marketplace is unavailable right now: {0}")]
    Unavailable(String),
}

/// Why no last backup can be taken of a service that is to be deleted, and what to do so that one can.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoLastBackup {
    #[error("Weft takes no backups of its app")]
    NotOfItsApp,
    #[error("it has no bucket for its backups. Give it one with `weft marketplace backup-config`")]
    NoBucket,
    #[error(
        "the team's bucket is not the one its backups went to any more. Point them at a bucket again with `weft \
         marketplace backup-config`"
    )]
    BucketChanged,
    #[error(
        "its server {server} is offline, and nothing was heard of it since {}. Wait until it calls again",
        since.to_the_minute()
    )]
    Offline { server: ServerId, since: Timestamp },
    #[error("it is being backed up. Wait until that ends")]
    BackingUp,
    #[error("it is being restored. Wait until that ends")]
    Restoring,
    #[error("it is stopped. Wait until it runs")]
    Stopped,
    #[error("it failed. Restore a backup into it first")]
    Failed,
}

/// `dumps/weft at https://s3.example.com`: a team may keep the bucket and change the prefix.
fn named(place: &BucketPlace) -> String {
    let BucketPlace { endpoint, bucket, prefix, .. } = place;
    if prefix.is_empty() {
        format!("{bucket} at {endpoint}")
    } else {
        format!("{bucket}/{prefix} at {endpoint}")
    }
}

/// Why nothing can begin on a service that stands so, and what to do.
fn stands(status: &ServiceStatus) -> &'static str {
    match status {
        ServiceStatus::Provisioning => "is not running yet: try again once it is",
        ServiceStatus::Running => "is running already",
        ServiceStatus::BackingUp => "is being backed up: try again once that ends",
        ServiceStatus::Restoring => "is being restored: try again once that ends",
        ServiceStatus::Failed => {
            "failed, so what it holds may be half of a restore: restore a backup into it first"
        }
        ServiceStatus::Stopped => "is stopped",
    }
}

impl From<MarketplaceStoreError> for MarketplaceError {
    fn from(error: MarketplaceStoreError) -> Self {
        match error {
            MarketplaceStoreError::NameTaken(name) => Self::NameTaken(name),
            MarketplaceStoreError::TooMany => Self::TooMany,
            // Said by `link`, `not_now` and `provision_entry` of the project, the service and the server they are about.
            MarketplaceStoreError::VariableTaken { .. }
            | MarketplaceStoreError::PortTaken(_)
            | MarketplaceStoreError::NoProject
            | MarketplaceStoreError::NoServer
            | MarketplaceStoreError::ServerStands(_)
            | MarketplaceStoreError::RunsNoServices
            | MarketplaceStoreError::NoRoom
            | MarketplaceStoreError::NotNow(_) => Self::Unavailable(error.to_string()),
            MarketplaceStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}
