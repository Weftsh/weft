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
    /// The last provision, backup, or restore failed; details are on the instance.
    Failed,
    /// Intentionally stopped; no connections accepted.
    Stopped,
}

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

    /// Whether the service may accept a link or a backup while in this status.
    pub const fn is_usable(self) -> bool {
        matches!(self, Self::Running | Self::BackingUp | Self::Restoring)
    }
}

impl fmt::Display for ServiceStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
