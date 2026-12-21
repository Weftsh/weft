//! The addresses alerts go to and the outbox, in memory, beside the activity log.

use std::time::Duration;

use weft_domain::{
    Activity, Alert, AlertAddress, AlertEnd, EmailAddress, MOST_ALERT_ADDRESSES, TeamAlertSettings, TeamId,
    Timestamp,
};
use weft_ports::{AddedAddress, AlertStore, AlertStoreError};

use crate::activity::{MemoryActivity, Named, Outboxed};
use crate::lock;

impl AlertStore for MemoryActivity {
    async fn add_address(
        &self,
        team: &TeamId,
        address: &EmailAddress,
        digest: &str,
        at: Timestamp,
        until: Timestamp,
    ) -> Result<AddedAddress, AlertStoreError> {
        let mut log = lock(&self.0);
        let token = Some((digest.to_owned(), until));
        if let Some(named) =
            log.addresses.iter_mut().find(|n| &n.team == team && &n.address.address == address)
        {
            if named.address.confirmed() {
                return Ok(AddedAddress::AlreadyConfirmed);
            }
            named.token = token;
            return Ok(AddedAddress::Waiting);
        }
        if log.addresses.iter().filter(|n| &n.team == team).count() >= MOST_ALERT_ADDRESSES {
            return Ok(AddedAddress::TooMany);
        }
        let address = AlertAddress { address: address.clone(), added_at: at, confirmed_at: None };
        log.addresses.push(Named { team: team.clone(), address, token });
        Ok(AddedAddress::Waiting)
    }

    async fn waiting(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> Result<Option<(TeamId, EmailAddress)>, AlertStoreError> {
        let log = lock(&self.0);
        Ok(log
            .addresses
            .iter()
            .find(|n| good(n, digest, now))
            .map(|n| (n.team.clone(), n.address.address.clone())))
    }

    async fn confirm(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> Result<Option<(TeamId, EmailAddress)>, AlertStoreError> {
        let mut log = lock(&self.0);
        let Some(named) = log.addresses.iter_mut().find(|n| good(n, digest, now)) else {
            return Ok(None);
        };
        named.address.confirmed_at = Some(now);
        named.token = None;
        Ok(Some((named.team.clone(), named.address.address.clone())))
    }

    async fn remove_address(&self, team: &TeamId, address: &EmailAddress) -> Result<bool, AlertStoreError> {
        let mut log = lock(&self.0);
        let before = log.addresses.len();
        log.addresses.retain(|n| !(&n.team == team && &n.address.address == address));
        Ok(log.addresses.len() < before)
    }

    async fn addresses(&self, team: &TeamId) -> Result<Vec<AlertAddress>, AlertStoreError> {
        let log = lock(&self.0);
        Ok(log.addresses.iter().filter(|n| &n.team == team).map(|n| n.address.clone()).collect())
    }

    async fn record_alert(&self, entry: Activity) -> Result<(), AlertStoreError> {
        let due = entry.at;
        let mut log = lock(&self.0);
        if log.addresses.iter().any(|n| n.team == entry.team && n.address.confirmed()) {
            log.next_alert += 1;
            let id = log.next_alert.to_string();
            log.outbox.push(Outboxed { id, entry: entry.clone(), tries: 0, due, sent_to: Vec::new() });
        }
        log.entries.push(entry);
        Ok(())
    }

    async fn enqueue_alert(&self, entry: Activity, due: Timestamp) -> Result<(), AlertStoreError> {
        let mut log = lock(&self.0);
        if log.addresses.iter().any(|n| n.team == entry.team && n.address.confirmed()) {
            log.next_alert += 1;
            let id = log.next_alert.to_string();
            log.outbox.push(Outboxed { id, entry, tries: 0, due, sent_to: Vec::new() });
        }
        Ok(())
    }

    async fn withdraw_unsent(&self, team: &TeamId, what_prefix: &str) -> Result<usize, AlertStoreError> {
        let mut log = lock(&self.0);
        let before = log.outbox.len();
        log.outbox.retain(|o| {
            !(o.entry.team == *team && o.entry.what.starts_with(what_prefix) && o.sent_to.is_empty())
        });
        Ok(before - log.outbox.len())
    }

    async fn note_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
        at: Timestamp,
    ) -> Result<(), AlertStoreError> {
        let mut log = lock(&self.0);
        if let Some((_, _, mailed)) =
            log.incidents.iter_mut().find(|(t, key, _)| t == team && key == incident_key)
        {
            *mailed = at;
        } else {
            log.incidents.push((team.clone(), incident_key.to_owned(), at));
        }
        Ok(())
    }

    async fn last_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
    ) -> Result<Option<Timestamp>, AlertStoreError> {
        Ok(lock(&self.0)
            .incidents
            .iter()
            .find(|(t, key, _)| t == team && key == incident_key)
            .map(|(_, _, at)| *at))
    }

    async fn team_alert_settings(&self, team: &TeamId) -> Result<TeamAlertSettings, AlertStoreError> {
        Ok(lock(&self.0).team_settings.get(team).cloned().unwrap_or_default())
    }

    async fn set_team_alert_settings(
        &self,
        team: &TeamId,
        settings: &TeamAlertSettings,
    ) -> Result<(), AlertStoreError> {
        lock(&self.0).team_settings.insert(team.clone(), settings.clone());
        Ok(())
    }

    async fn claim_alerts(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> Result<Vec<Alert>, AlertStoreError> {
        let mut log = lock(&self.0);
        let mut due: Vec<&mut Outboxed> = log.outbox.iter_mut().filter(|o| o.due <= now).collect();
        due.sort_by_key(|o| (o.entry.at, o.id.parse::<u64>().unwrap_or_default()));
        Ok(due
            .into_iter()
            .take(limit)
            .map(|outboxed| {
                outboxed.tries += 1;
                outboxed.due = now.plus(lease);
                Alert {
                    id: outboxed.id.clone(),
                    entry: outboxed.entry.clone(),
                    tries: outboxed.tries,
                    sent_to: outboxed.sent_to.clone(),
                }
            })
            .collect())
    }

    async fn mailed(
        &self,
        alert: &Alert,
        address: &EmailAddress,
        at: Timestamp,
    ) -> Result<bool, AlertStoreError> {
        let mut log = lock(&self.0);
        let Some(outboxed) = log.outbox.iter_mut().find(|o| o.id == alert.id && o.tries == alert.tries)
        else {
            return Ok(false);
        };
        if !outboxed.sent_to.contains(address) {
            outboxed.sent_to.push(address.clone());
        }
        log.mails.push((alert.entry.team.clone(), at));
        Ok(true)
    }

    async fn mails_since(&self, team: &TeamId, since: Timestamp) -> Result<usize, AlertStoreError> {
        Ok(lock(&self.0).mails.iter().filter(|(t, at)| t == team && *at >= since).count())
    }

    async fn end_alert(&self, alert: &Alert, end: AlertEnd) -> Result<bool, AlertStoreError> {
        let mut log = lock(&self.0);
        let Some(at) = log.outbox.iter().position(|o| o.id == alert.id && o.tries == alert.tries) else {
            return Ok(false);
        };
        match (end, log.outbox.get_mut(at)) {
            (AlertEnd::Retry(next), Some(outboxed)) => outboxed.due = next,
            _ => drop(log.outbox.remove(at)),
        }
        Ok(true)
    }
}

/// Whether `named` waits for the token `digest` is of, and it still works at `now`.
fn good(named: &Named, digest: &str, now: Timestamp) -> bool {
    named.token.as_ref().is_some_and(|(kept, until)| kept == digest && now <= *until)
}
