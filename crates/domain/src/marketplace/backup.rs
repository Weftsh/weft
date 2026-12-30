//! BYO-S3 backup & one-click restore contract for stateful marketplace services.

use std::fmt;

use super::name::MarketplaceName;
use super::template::TemplateId;
use crate::ids::{BackupId, ServiceId, TeamId};
use crate::{BucketPlace, CronSchedule, Timestamp};

/// The most dumps the control plane keeps record of for one service: past them it forgets the oldest, whose object stays in
/// the team's bucket.
pub const MAX_BACKUPS_KEPT: usize = 50;
/// The most failed backups it keeps record of for one service.
pub const MAX_FAILURES_KEPT: usize = 10;
/// The most dumps it keeps record of for all the services a team has deleted.
pub const MAX_BACKUPS_OF_DELETED: usize = 200;

/// A SHA-256, as 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sha256Hex(String);

impl Sha256Hex {
    /// `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        (text.len() == 64 && text.bytes().all(is_hex)).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether a template supports backups to the user's own S3-compatible bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupCapability {
    /// The template can push backups to a user-configured S3 bucket.
    pub byo_s3: bool,
    /// The agent can run a scheduled backup when a cron is set.
    pub scheduled: bool,
    /// One-click restore from a backup object in that bucket.
    pub restore: bool,
}

impl BackupCapability {
    pub const NONE: Self = Self { byo_s3: false, scheduled: false, restore: false };
    pub const FULL: Self = Self { byo_s3: true, scheduled: true, restore: true };
}

/// What a finished backup left in the bucket. Whoever may write to that bucket may change it, and a restore runs what it
/// holds as the database's owner, the role linked apps sign in as: a server restores only what still has this digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dump {
    pub bytes: u64,
    pub sha256: Sha256Hex,
}

/// Where a backup stands. There is no complete one without what it left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupState {
    Pending,
    Complete { dump: Dump, at: Timestamp },
    Failed { why: String, at: Timestamp },
}

impl BackupState {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Complete { .. } => "complete",
            Self::Failed { .. } => "failed",
        }
    }
}

/// The records to forget, of `newest_first`: past the newest `dumps` complete ones, and past the newest `failures` that
/// failed, apart, so that failing again and again never pushes out a dump someone may restore. Their objects stay in the
/// team's own bucket, theirs to keep or remove. The one in hand is never forgotten.
pub fn to_forget(newest_first: &[BackupRecord], dumps: usize, failures: usize) -> Vec<BackupId> {
    let past = |kept: usize, of: fn(&BackupState) -> bool| {
        newest_first.iter().filter(move |record| of(&record.state)).skip(kept).map(|record| record.id.clone())
    };
    past(dumps, |state| matches!(state, BackupState::Complete { .. }))
        .chain(past(failures, |state| matches!(state, BackupState::Failed { .. })))
        .collect()
}

/// What opens the bucket of a service's backups.
#[derive(Clone, PartialEq, Eq)]
pub enum BackupKey {
    /// A key of its own, its secret sealed at rest and never logged.
    Own { access_key: String, sealed_secret: Vec<u8> },
    /// The one the team has for its own bucket. It is read there each time, and no copy is kept with the service: what is
    /// sealed is nothing, so that this opens as every other value does, for a change of the key they are sealed under and
    /// for the release before.
    Teams { sealed_nothing: Vec<u8> },
}

/// Whose it is, and nothing of it.
impl fmt::Debug for BackupKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Own { .. } => "Own",
            Self::Teams { .. } => "Teams",
        })
    }
}

/// Where one service's backups go, and what opens it.
#[derive(Clone, PartialEq, Eq)]
pub struct MarketplaceBackupConfig {
    pub service: ServiceId,
    pub team: TeamId,
    /// The team's bucket as it was when the service was pointed there, for one that goes by the team's key: the team may
    /// have another since.
    pub place: BucketPlace,
    pub key: BackupKey,
    /// When it is backed up by itself; `None` means on demand only.
    pub schedule: Option<CronSchedule>,
    pub connected_at: Timestamp,
}

impl fmt::Debug for MarketplaceBackupConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceBackupConfig")
            .field("service", &self.service)
            .field("team", &self.team)
            .field("place", &self.place)
            .field("key", &self.key)
            .field("schedule", &self.schedule)
            .field("connected_at", &self.connected_at)
            .finish_non_exhaustive()
    }
}

/// Where a service's backups go, as it is shown: with no key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupsTo {
    pub place: BucketPlace,
    /// Whether that is the team's own bucket, opened with the team's key.
    pub own_bucket: bool,
    /// When it is backed up by itself; `None` means on demand only.
    pub schedule: Option<CronSchedule>,
}

impl BackupsTo {
    /// Whether nothing goes there any more: it was the team's bucket, and `teams`, the one the team has now, is another.
    pub fn changed(&self, teams: Option<&BucketPlace>) -> bool {
        self.own_bucket && !teams.is_some_and(|teams| same_bucket(teams, &self.place))
    }
}

impl From<&MarketplaceBackupConfig> for BackupsTo {
    fn from(config: &MarketplaceBackupConfig) -> Self {
        Self {
            place: config.place.clone(),
            own_bucket: matches!(config.key, BackupKey::Teams { .. }),
            schedule: config.schedule.clone(),
        }
    }
}

/// Whether two places are one bucket, whatever region either of them says.
pub fn same_bucket(one: &BucketPlace, other: &BucketPlace) -> bool {
    (&one.endpoint, &one.bucket, &one.prefix) == (&other.endpoint, &other.bucket, &other.prefix)
}

/// One backup of a service: the object it is in the team's bucket, and what it was of. It outlives the service, whose dump
/// it is when the service is deleted by mistake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRecord {
    pub id: BackupId,
    pub service: ServiceId,
    /// The service's name when it was made.
    pub service_name: MarketplaceName,
    pub template: TemplateId,
    pub team: TeamId,
    /// The bucket it was made to, which the service's config may name no longer.
    pub place: BucketPlace,
    /// Object key inside that bucket, under its prefix.
    pub object_key: String,
    pub state: BackupState,
    pub created_at: Timestamp,
    /// Whether the service's schedule began it, and no person.
    pub scheduled: bool,
}

/// Why a backup cannot be restored into a service.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CannotRestore {
    #[error("it is {0}, and only a complete one can be restored")]
    NotComplete(&'static str),
    #[error("it is a backup of {0}, which is not what this service is")]
    AnotherTemplate(TemplateId),
    #[error(
        "it is in the bucket {bucket} at {endpoint}, where this service's backups do not go: point them there first"
    )]
    AnotherBucket { bucket: String, endpoint: String },
}

impl BackupRecord {
    /// Whether `place` is the bucket it was made to, whatever region either of them says.
    pub fn is_in(&self, place: &BucketPlace) -> bool {
        same_bucket(&self.place, place)
    }

    /// Whether it can be restored into a service of `template` whose backups go to `place`, with the key for that bucket
    /// and no other: its own service, or another of the team's in place of one that is gone.
    pub fn restores_into(&self, template: &TemplateId, place: &BucketPlace) -> Result<(), CannotRestore> {
        if !matches!(self.state, BackupState::Complete { .. }) {
            return Err(CannotRestore::NotComplete(self.state.as_str()));
        }
        if self.template != *template {
            return Err(CannotRestore::AnotherTemplate(self.template.clone()));
        }
        if !self.is_in(place) {
            let BucketPlace { endpoint, bucket, .. } = self.place.clone();
            return Err(CannotRestore::AnotherBucket { bucket, endpoint });
        }
        Ok(())
    }
}
