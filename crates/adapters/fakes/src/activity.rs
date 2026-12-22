//! The activity log in memory, with the addresses alerts go to and the outbox beside it (`alerts.rs`), so an alert
//! is written with its entry.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{Activity, AlertAddress, EmailAddress, TeamAlertSettings, TeamId, Timestamp, without_nul};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryActivity(
    pub(crate) Mutex<Log>,
    /// Whether the next word is not written (`fail_next_word`).
    pub(crate) AtomicBool,
);

#[derive(Debug, Default)]
pub(crate) struct Log {
    pub(crate) entries: Vec<Activity>,
    pub(crate) addresses: Vec<Named>,
    pub(crate) outbox: Vec<Outboxed>,
    /// Each alert mail sent: its team and when.
    pub(crate) mails: Vec<(TeamId, Timestamp)>,
    /// Each confirmation mail counted: its team, its address and when, removed or not.
    pub(crate) confirmations: Vec<(TeamId, EmailAddress, Timestamp)>,
    /// When a connection incident was last mailed, by team and key (decision 0196).
    pub(crate) incidents: Vec<(TeamId, String, Timestamp)>,
    /// Team uptime alert defaults (decision 0197).
    pub(crate) team_settings: BTreeMap<TeamId, TeamAlertSettings>,
    pub(crate) next_alert: u64,
    /// The team whose entries a test has refused.
    pub(crate) refusing: Option<TeamId>,
}

impl MemoryActivity {
    /// From now on `team`'s entries cannot be written, as when a store fails part of the way through a pass.
    pub fn refuse_for(&self, team: &TeamId) {
        lock(&self.0).refusing = Some(team.clone());
    }

    /// Whether an entry of `team`'s written on its own, by `record` or `record_alert`, is one a test has refused.
    pub(crate) fn refuses(&self, log: &Log, team: &TeamId) -> bool {
        self.1.swap(false, Ordering::Relaxed) || log.refusing.as_ref() == Some(team)
    }
}

impl Log {
    pub(crate) fn keep(&mut self, entry: Activity) {
        let (what, why) = (without_nul(entry.what), without_nul(entry.why));
        self.entries.push(Activity { what, why, ..entry });
    }
}

/// An address a team named, with its token's digest and how long it works while it waits.
#[derive(Debug)]
pub(crate) struct Named {
    pub(crate) team: TeamId,
    pub(crate) address: AlertAddress,
    pub(crate) token: Option<(String, Timestamp)>,
}

/// An alert in the outbox.
#[derive(Debug)]
pub(crate) struct Outboxed {
    pub(crate) id: String,
    pub(crate) entry: Activity,
    pub(crate) tries: u32,
    /// When it may next be claimed: the time a failed send set, or when the lease it is claimed under runs out.
    pub(crate) due: Timestamp,
    pub(crate) sent_to: Vec<EmailAddress>,
}

impl ActivityStore for MemoryActivity {
    async fn record(&self, entry: Activity) -> Result<(), ActivityStoreError> {
        let mut log = lock(&self.0);
        if self.refuses(&log, &entry.team) {
            return Err(ActivityStoreError::Unavailable("the fake log was told to refuse them".to_owned()));
        }
        log.keep(entry);
        Ok(())
    }

    async fn recent(&self, team: &TeamId, limit: usize) -> Result<Vec<Activity>, ActivityStoreError> {
        Ok(lock(&self.0).entries.iter().rev().filter(|e| &e.team == team).take(limit).cloned().collect())
    }

    async fn recent_done_and_not(
        &self,
        team: &TeamId,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let (mut done, mut not) = (0, 0);
        let log = lock(&self.0);
        let newest = log.entries.iter().rev().filter(|e| &e.team == team);
        let among = newest.filter(|entry| {
            let seen = if entry.done { &mut done } else { &mut not };
            *seen += 1;
            *seen <= limit
        });
        Ok(among.cloned().collect())
    }

    async fn recent_by(
        &self,
        team: &TeamId,
        by: &str,
        limit: usize,
    ) -> Result<Vec<Activity>, ActivityStoreError> {
        let log = lock(&self.0);
        Ok(log.entries.iter().rev().filter(|e| &e.team == team && e.by == by).take(limit).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::activity_store_contract!((MemoryActivity::default(), ()));
    weft_testkit::alert_store_contract!((MemoryActivity::default(), ()));
}
