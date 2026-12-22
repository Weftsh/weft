//! Where a marketplace service stands: provisioned, running, backing up, restoring, failed, or stopped.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServiceStatus {
    /// The control plane has the instance; the agent has not yet confirmed it is listening.
    Provisioning,
    /// Listening and ready to accept connections.
    Running,
    /// A backup to the team's BYO-S3 bucket is in progress.
    BackingUp,
    /// A restore from a backup in the team's BYO-S3 bucket is in progress.
    Restoring,
    /// It could not be provisioned, or its last restore did not end; details are on the instance.
    Failed,
    /// Intentionally stopped; no connections accepted.
    Stopped,
}

/// What moves a service from one status to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServiceEvent {
    /// Its server runs it, and it listens.
    Started,
    /// It could not be provisioned.
    Failed,
    Stopped,
    BackupBegan,
    /// It was backed up, or could not be: either way it is as it was.
    BackupEnded,
    RestoreBegan,
    RestoreEnded,
    /// Its restore did not end, so its data is part old, part new.
    RestoreFailed,
}

impl ServiceEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::BackupBegan => "backup_began",
            Self::BackupEnded => "backup_ended",
            Self::RestoreBegan => "restore_began",
            Self::RestoreEnded => "restore_ended",
            Self::RestoreFailed => "restore_failed",
        }
    }
}

/// Every step a service takes, and there is no other: `specs/tla/ServiceOps.tla`'s `Transitions`, held equal by a test.
/// One backup or restore runs at a time, and a service whose restore did not end leaves `failed` only by one that does.
pub const TRANSITIONS: [(ServiceStatus, ServiceEvent, ServiceStatus); 10] = {
    use ServiceEvent as On;
    use ServiceStatus::{BackingUp, Failed, Provisioning, Restoring, Running, Stopped};
    [
        (Provisioning, On::Started, Running),
        (Provisioning, On::Failed, Failed),
        (Running, On::Stopped, Stopped),
        (Stopped, On::Started, Running),
        (Running, On::BackupBegan, BackingUp),
        (BackingUp, On::BackupEnded, Running),
        (Running, On::RestoreBegan, Restoring),
        (Failed, On::RestoreBegan, Restoring),
        (Restoring, On::RestoreEnded, Running),
        (Restoring, On::RestoreFailed, Failed),
    ]
};

impl ServiceStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Running => "running",
            Self::BackingUp => "backing_up",
            Self::Restoring => "restoring",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "provisioning" => Some(Self::Provisioning),
            "running" => Some(Self::Running),
            "backing_up" => Some(Self::BackingUp),
            "restoring" => Some(Self::Restoring),
            "failed" => Some(Self::Failed),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }

    /// Whether an app linked to it finds something listening: a service not started yet, stopped, or left half restored
    /// is not one to point production at.
    pub const fn is_usable(self) -> bool {
        matches!(self, Self::Running | Self::BackingUp | Self::Restoring)
    }

    /// Where `event` takes it, `None` where it cannot happen now.
    pub fn after(self, event: ServiceEvent) -> Option<Self> {
        TRANSITIONS.iter().find(|(from, on, _)| (*from, *on) == (self, event)).map(|(_, _, to)| *to)
    }
}

impl fmt::Display for ServiceStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
