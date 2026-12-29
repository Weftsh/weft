//! What a team is told of its servers and productions, in memory: the word written in the activity log under its lock
//! while the change is made under the other store's, so that both are made or neither.

use std::sync::atomic::Ordering;

use weft_domain::{Activity, Held, ServerId, ServerLabel, ServerRecord, Standing, TeamId, Timestamp};
use weft_ports::{EndOf, Mail, ServerStoreError, TellsOfServers, Word};

use crate::activity::{Log, Outboxed};
use crate::{MemoryActivity, MemoryServers, lock};

impl Log {
    /// Puts `alert` in the outbox, due at `due`, when its team has a confirmed address.
    pub(crate) fn mail(&mut self, alert: &Activity, due: Timestamp) {
        if self.addresses.iter().any(|n| n.team == alert.team && n.address.confirmed()) {
            self.next_alert += 1;
            let id = self.next_alert.to_string();
            self.outbox.push(Outboxed { id, entry: alert.clone(), tries: 0, due, sent_to: Vec::new() });
        }
    }

    fn end(&mut self, end: &EndOf, entry: &Activity) {
        let before = self.outbox.len();
        self.outbox.retain(|o| {
            !(o.entry.team == entry.team && o.entry.what.starts_with(&end.begins) && o.sent_to.is_empty())
        });
        let taken_back = self.outbox.len() < before;
        let incident = self.incidents.iter().find(|(t, key, _)| *t == entry.team && *key == end.incident);
        let mailed = incident.is_some_and(|(_, _, at)| *at >= end.since);
        if let Some(alert) = end.alert.as_ref().filter(|_| !taken_back && mailed) {
            self.mail(alert, end.due);
        }
    }
}

impl MemoryActivity {
    /// The next word is not written, nor the change it tells of made: as when Postgres goes away before it has all.
    pub fn fail_next_word(&self) {
        self.fail_word_after(0);
    }

    /// As `fail_next_word`, of the word that comes once `written` more are.
    pub fn fail_word_after(&self, written: usize) {
        self.1.store(written + 1, Ordering::Relaxed);
    }

    /// Writes `word`, or says why not, having written nothing of it. As Postgres does, an entry is written without the NULs
    /// in its text, and an alert with one is refused.
    pub(crate) fn say(&self, word: &Word) -> Result<(), String> {
        self.say_all(std::slice::from_ref(word))
    }

    /// As `say`, of all `words` or none.
    pub(crate) fn say_all(&self, words: &[Word]) -> Result<(), String> {
        let nul = |said: &Activity| said.what.contains('\0') || said.why.contains('\0');
        let unwritable = |word: &Word| {
            let alert = match &word.mail {
                Mail::None => None,
                Mail::From { alert, .. } => Some(alert),
                Mail::End(end) => end.alert.as_ref(),
            };
            alert.is_some_and(nul)
        };
        if words.is_empty() {
            return Ok(());
        }
        let left = self.1.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1));
        if left == Ok(1) || words.iter().any(unwritable) {
            return Err("the word could not be written".to_owned());
        }
        let mut log = lock(&self.0);
        if words.iter().any(|word| log.refusing.as_ref() == Some(&word.entry.team)) {
            return Err(crate::activity::REFUSED.to_owned());
        }
        for word in words {
            log.entries.push(crate::activity::without_nuls(word.entry.clone()));
            match &word.mail {
                Mail::None => {}
                Mail::From { alert, due } => log.mail(alert, *due),
                Mail::End(end) => log.end(end, &word.entry),
            }
        }
        Ok(())
    }
}

impl MemoryServers {
    /// `ServerStore::bury`, with the word that tells of it, if any: both or neither.
    pub(crate) fn buries(
        &self,
        server: &ServerId,
        team: &TeamId,
        now: Timestamp,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        if servers.contains_key(server) {
            return Ok(false);
        }
        // Its agent never called: it was last seen at the epoch, so it reads as offline.
        let tombstone = ServerRecord {
            id: server.clone(),
            team: team.clone(),
            agent_version: String::new(),
            first_seen: now,
            last_seen: Timestamp::from_millis(0),
            memory_mb: None,
            cpus: None,
            arch: None,
            address: None,
            standing: Standing::Retired,
            labels: ServerLabel::every(),
            updates_itself: false,
            router_down: false,
            edge_ready: false,
            edge_address: None,
            builds_ahead: false,
            plain_processes: false,
            takes_spreads: false,
            takes_memory: false,
            runs_services: false,
            services_mb: 0,
            router_key: None,
            held: Held::default(),
            offline_since: None,
            bucket_away: None,
            router_version: None,
        };
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        servers.insert(server.clone(), tombstone);
        Ok(true)
    }
}

impl TellsOfServers<MemoryActivity> for MemoryServers {
    async fn went_offline(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        if record.offline_since.is_some() || record.standing == Standing::Retired || record.last_seen != last
        {
            return Ok(false);
        }
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        record.offline_since = Some(last);
        Ok(true)
    }

    async fn failed(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        if record.offline_since.is_some() || record.standing == Standing::Retired {
            return Ok(false);
        }
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        record.offline_since = Some(last);
        Ok(true)
    }

    async fn came_back(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        since: Timestamp,
        cutoff: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        if record.offline_since != Some(since) || record.last_seen <= cutoff || record.last_seen <= since {
            return Ok(false);
        }
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        record.offline_since = None;
        Ok(true)
    }

    async fn stand_telling(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        from: Standing,
        to: Standing,
        autoscaler: bool,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.stands(server, from, to, autoscaler, Some((activity, word)))
    }

    async fn bury_telling(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        team: &TeamId,
        now: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.buries(server, team, now, Some((activity, word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_servers_contract!(((MemoryServers::default(), MemoryActivity::default()), ()));
}
