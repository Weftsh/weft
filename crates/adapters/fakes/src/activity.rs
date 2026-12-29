//! The activity log in memory, with the addresses alerts go to and the outbox beside it (`alerts.rs`), so an alert
//! is written with its entry.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use weft_domain::{Activity, AlertAddress, EmailAddress, TeamAlertSettings, TeamId, Timestamp, without_nul};
use weft_ports::{ActivityStore, ActivityStoreError};

use crate::lock;

/// Every clone is the same log.
#[derive(Debug, Clone, Default)]
pub struct MemoryActivity(
    pub(crate) Arc<Mutex<Log>>,
    /// Which word from now is not written, the next one being 1 (`fail_word_after`): none at 0.
    pub(crate) Arc<AtomicUsize>,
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
    /// Whether one author's entries cannot be read.
    pub(crate) unread: bool,
    /// What naming an address, and reading those there are, fails with.
    pub(crate) failing_addresses: Option<String>,
}

pub(crate) const REFUSED: &str = "the fake log was told to refuse them";

/// `entry` as the log keeps it: Postgres takes no NUL in its text.
pub(crate) fn without_nuls(entry: Activity) -> Activity {
    Activity { what: without_nul(entry.what), why: without_nul(entry.why), ..entry }
}

impl MemoryActivity {
    /// From now on `team`'s entries cannot be written, as when a store fails part of the way through a pass.
    pub fn refuse_for(&self, team: &TeamId) {
        lock(&self.0).refusing = Some(team.clone());
    }

    /// Whether one author's entries cannot be read from now on, as when a store fails part of the way through a pass.
    pub fn fail_recent_by(&self, failing: bool) {
        lock(&self.0).unread = failing;
    }

    /// Makes naming an address for alerts, and reading those there are, fail from now on, saying `words`: a database's
    /// own can quote what it was given.
    pub fn fail_addresses(&self, words: &str) {
        lock(&self.0).failing_addresses = Some(words.to_owned());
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
        if log.refusing.as_ref() == Some(&entry.team) {
            return Err(ActivityStoreError::Unavailable(REFUSED.to_owned()));
        }
        log.entries.push(without_nuls(entry));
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
        if log.unread {
            return Err(ActivityStoreError::Unavailable(REFUSED.to_owned()));
        }
        Ok(log.entries.iter().rev().filter(|e| &e.team == team && e.by == by).take(limit).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::activity_store_contract!((MemoryActivity::default(), ()));
    weft_testkit::alert_store_contract!((MemoryActivity::default(), ()));
}
