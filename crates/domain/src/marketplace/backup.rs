//! BYO-S3 backup & one-click restore contract for stateful marketplace services.

use std::fmt;

use crate::ids::{BackupId, ServiceId, TeamId};
use crate::{BucketPlace, Timestamp};

/// Most completed backups the control plane lists per service (older ones remain in the bucket).
pub const MAX_BACKUPS_KEPT: usize = 50;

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

/// Where a backup stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BackupStatus {
    Pending,
    Complete,
    Failed,
}

impl BackupStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Complete => "complete",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "complete" => Some(Self::Complete),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

impl fmt::Display for BackupStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fields to apply when completing or failing a backup record (scoped by team + service + id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupUpdate {
    pub status: BackupStatus,
    pub bytes: Option<u64>,
    pub finished_at: Option<Timestamp>,
    pub detail: Option<String>,
}

/// BYO-S3 credentials for one service's backups: sealed at rest, never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct MarketplaceBackupConfig {
    pub service: ServiceId,
    pub team: TeamId,
    pub place: BucketPlace,
    pub access_key: String,
    pub sealed_secret: Vec<u8>,
    /// Optional cron (five fields); `None` means on-demand only.
    pub schedule: Option<String>,
    pub connected_at: Timestamp,
}

impl fmt::Debug for MarketplaceBackupConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceBackupConfig")
            .field("service", &self.service)
            .field("team", &self.team)
            .field("place", &self.place)
            .field("schedule", &self.schedule)
            .field("connected_at", &self.connected_at)
            .finish_non_exhaustive()
    }
}

/// One backup of a service, pointed at an object in the user's bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRecord {
    pub id: BackupId,
    pub service: ServiceId,
    pub team: TeamId,
    /// Object key inside the configured bucket/prefix.
    pub object_key: String,
    pub status: BackupStatus,
    pub bytes: Option<u64>,
    pub created_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub detail: Option<String>,
}
