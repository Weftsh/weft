//! The backups and restores a server runs on a service (decision 0214), as `specs/tla/ServiceOps.tla` models them: one at a
//! time, begun only where `TRANSITIONS` lets it, each with an id its server answers with and an end past which it is
//! over whatever became of the server. A word on any but the work in hand is late, and changes nothing.

use std::time::Duration;

use super::backup::{BackupRecord, BackupState, Dump};
use super::instance::MarketplaceService;
use super::status::{ServiceEvent, ServiceStatus};
use crate::Timestamp;
use crate::ids::{BackupId, ServiceWorkId};

/// The longest one backup or restore may take. Its server is told when that is and stops it by then, so that the next
/// never runs beside it.
pub const WORK_LASTS: Duration = Duration::from_secs(6 * 60 * 60);

/// The backup or restore a service's server is running on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceWork {
    pub id: ServiceWorkId,
    /// The backup it makes, or the one it restores.
    pub backup: BackupId,
    pub until: Timestamp,
    /// The delete that waits for this backup. It is part of the work, so it is over with it.
    pub last: Option<Deletion>,
}

/// What was said as a service was asked to be deleted once its last backup is complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deletion {
    /// Whether the projects it is linked to are deployed again then.
    pub redeploy: bool,
}

/// What a service's server is to do on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewWork {
    /// Make this backup, its record kept from the moment it begins.
    Backup(Box<BackupRecord>),
    /// The same, and the service goes in the step that keeps it as complete, and in no other.
    LastBackup(Box<BackupRecord>, Deletion),
    Restore(BackupId),
}

impl NewWork {
    /// The record of the backup it makes.
    pub fn record(&self) -> Option<&BackupRecord> {
        match self {
            Self::Backup(record) | Self::LastBackup(record, _) => Some(record),
            Self::Restore(_) => None,
        }
    }
}

/// How a server says a backup or a restore ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkEnd {
    BackedUp(Dump),
    Restored,
    Failed(String),
}

/// How a backup's record ends, with the work that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordEnd {
    pub backup: BackupId,
    pub state: BackupState,
    /// The delete that waited for it.
    pub last: Option<Deletion>,
}

impl RecordEnd {
    /// The delete it completes: whoever keeps this record removes the service in the same step.
    pub fn deletes(&self) -> Option<Deletion> {
        self.last.filter(|_| matches!(self.state, BackupState::Complete { .. }))
    }
}

const GOES: &str = "deleted once this last backup is complete";
const TOO_LONG: &str = "its server did not say it ended in the time it had";

impl MarketplaceService {
    /// Begins a backup or a restore, or says where the service stands, which does not let it.
    pub fn begin(&mut self, id: ServiceWorkId, work: &NewWork, now: Timestamp) -> Result<(), ServiceStatus> {
        let (event, backup, last) = match work {
            NewWork::Backup(record) => (ServiceEvent::BackupBegan, &record.id, None),
            NewWork::LastBackup(record, deletion) => (ServiceEvent::BackupBegan, &record.id, Some(*deletion)),
            // It would end running and with no port, and failed again it would pass for one that never ran.
            NewWork::Restore(_) if self.never_ran() => return Err(self.status),
            NewWork::Restore(backup) => (ServiceEvent::RestoreBegan, backup, None),
        };
        self.status = self.status.after(event).ok_or(self.status)?;
        self.work = Some(ServiceWork { id, backup: backup.clone(), until: now.plus(WORK_LASTS), last });
        self.detail = last.map(|_| GOES.to_owned());
        Ok(())
    }

    /// Whether no app can ever have written to it: only a server that says it runs gives a service its port.
    pub fn never_ran(&self) -> bool {
        match self.status {
            ServiceStatus::Provisioning => true,
            ServiceStatus::Failed => self.port.is_none(),
            ServiceStatus::Running
            | ServiceStatus::BackingUp
            | ServiceStatus::Restoring
            | ServiceStatus::Stopped => false,
        }
    }

    /// Ends the work `id` as its server says it ended, with how the record of the backup it made ends; `None`, and nothing
    /// changed, when that is not the work in hand or not a way it can end.
    pub fn finish(&mut self, id: &ServiceWorkId, end: WorkEnd, now: Timestamp) -> Option<Option<RecordEnd>> {
        let work = self.work.as_ref().filter(|work| work.id == *id)?;
        let backs_up = self.status == ServiceStatus::BackingUp;
        let (event, detail, state) = match end {
            WorkEnd::BackedUp(dump) => {
                (ServiceEvent::BackupEnded, None, Some(BackupState::Complete { dump, at: now }))
            }
            WorkEnd::Restored => (ServiceEvent::RestoreEnded, None, None),
            WorkEnd::Failed(why) if backs_up => {
                let stays = work.last.map(|_| format!("not deleted, as its last backup failed: {why}"));
                (ServiceEvent::BackupEnded, stays, Some(BackupState::Failed { why, at: now }))
            }
            WorkEnd::Failed(why) => (ServiceEvent::RestoreFailed, Some(why), None),
        };
        let status = self.status.after(event)?;
        let record = state.map(|state| RecordEnd { backup: work.backup.clone(), state, last: work.last });
        (self.status, self.detail, self.work) = (status, detail, None);
        Some(record)
    }

    /// As it stands at `now`: work past its end has failed. A backup leaves the service as it was, and its record failed; a
    /// restore leaves it failed, to be restored again.
    pub fn settle(&mut self, now: Timestamp) -> Option<RecordEnd> {
        let work = self.work.clone().filter(|work| work.until <= now)?;
        self.finish(&work.id, WorkEnd::Failed(TOO_LONG.to_owned()), work.until).flatten()
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
pub(super) mod tests;
