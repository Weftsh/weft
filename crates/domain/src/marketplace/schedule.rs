//! Services backed up by themselves, at the times their schedule names in UTC (decision 0214), as
//! `specs/tla/ServiceOps.tla` models it. What a service keeps is the next of those times. A turn is taken once that has
//! come, however late: it moves on to the first one past now, so all the times nobody looked at come to one backup.

use super::backup::{BackupRecord, BackupState, MarketplaceBackupConfig};
use super::instance::MarketplaceService;
use super::work::NewWork;
use crate::ids::{BackupId, ServiceWorkId};
use crate::{Activity, BucketArea, BucketPlace, CronSchedule, Timestamp};

/// When a schedule is due that names no day there is, such as 31 February: the last moment a store keeps.
pub const NEVER: Timestamp = Timestamp::from_millis(i64::MAX as u64);

/// When a service is next due, of a schedule that counts from `from`: never in the minute that falls in.
pub fn next_due(schedule: &CronSchedule, from: Timestamp) -> Timestamp {
    schedule.next_after(from).unwrap_or(NEVER)
}

impl MarketplaceService {
    /// A backup of it that begins at `now`, to `place`.
    pub fn new_backup(&self, id: BackupId, place: BucketPlace, now: Timestamp) -> BackupRecord {
        BackupRecord {
            object_key: format!("{}{}/{}/{id}.dump", BucketArea::Marketplace.prefix(), self.team, self.name),
            id,
            service: self.id.clone(),
            service_name: self.name.clone(),
            template: self.template.clone(),
            team: self.team.clone(),
            place,
            state: BackupState::Pending,
            created_at: now,
            scheduled: false,
        }
    }

    /// Takes its turn at `now`: when it is due from then on, and the backup this began, if it was `due` and stands where one
    /// may begin. `due` is `None` where nobody has said yet, and is then counted from when the schedule was given.
    pub fn take_turn(
        &mut self,
        config: &MarketplaceBackupConfig,
        due: Option<Timestamp>,
        (work, backup): (ServiceWorkId, BackupId),
        now: Timestamp,
    ) -> Option<(Timestamp, Option<BackupRecord>)> {
        let schedule = config.schedule.as_ref()?;
        let due = due.unwrap_or_else(|| next_due(schedule, config.connected_at));
        if due > now {
            return Some((due, None));
        }
        let record = BackupRecord { scheduled: true, ..self.new_backup(backup, config.place.clone(), now) };
        let begun = self.begin(work, &NewWork::Backup(Box::new(record.clone())), now);
        Some((next_due(schedule, now), begun.ok().map(|()| record)))
    }
}

impl BackupRecord {
    /// What its team's activity log says as it ends, when nobody was there to see it: that it failed, where the schedule
    /// began it, and what became of its service, where it was the `last` one before a delete.
    pub fn entry(&self, last: bool) -> Option<Activity> {
        let (name, id) = (&self.service_name, &self.id);
        let (at, what, why, done) = match &self.state {
            BackupState::Complete { at, .. } if last => (
                at,
                format!("deleted the marketplace service {name}"),
                format!("its last backup {id} is complete"),
                true,
            ),
            BackupState::Failed { why, at } if last || self.scheduled => {
                let what = if last {
                    format!("did not delete the marketplace service {name}")
                } else {
                    format!("could not back up {name} on its schedule")
                };
                let backup = if last { "its last backup" } else { "the backup" };
                (at, what, format!("{backup} {id} failed: {why}"), false)
            }
            _ => return None,
        };
        Some(Activity { team: self.team.clone(), at: *at, by: "weft".to_owned(), what, why, done })
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
