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
    /// What its team's activity log says of it: that it failed, when nobody was there to see it.
    pub fn entry(&self) -> Option<Activity> {
        let BackupState::Failed { why, at } = &self.state else { return None };
        self.scheduled.then(|| Activity {
            team: self.team.clone(),
            at: *at,
            by: "weft".to_owned(),
            what: format!("could not back up {} on its schedule", self.service_name),
            why: format!("the backup {} failed: {why}", self.id),
            done: false,
        })
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
