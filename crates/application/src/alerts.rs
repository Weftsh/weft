//! Alerts by email (decision 0100): the addresses a team names, each confirmed by a link mailed to it, and the pass
//! that mails each alert in the outbox to the team's confirmed addresses (`specs/tla/AlertOutbox.tla`).

use std::time::Duration;

use weft_domain::{
    ALERT_BURST_WINDOW, ALERT_LEASE, ALERTS_PER_BURST, ALERTS_PER_HOUR, Alert, AlertAddress, AlertEnd,
    CONFIRM_WITHIN, CONFIRMATION_COOLDOWN, CONFIRMATIONS_BY_TEAM, ConfirmationWait, EmailAddress,
    EmailAddressError, GIVE_UP_AFTER, MOST_ALERT_ADDRESSES, TeamAlertSettings, TeamId, Timestamp, alert_mail,
    burst_digest_entry, burst_digest_key, clamp_downtime_delay, confirmation_mail, incident_project,
    incident_server, is_burst_digest, is_connection_incident, is_uptime_incident, server_incident_key,
    uptime_incident_key,
};
use weft_ports::{AddedAddress, AlertStore, AlertStoreError, Clock, Mailer, MailerError, Tokens};

/// How long a lease must still have to run for a mail to be sent under it: more than a send takes, the SMTP adapter's
/// time limit with room to spare.
pub const SEND_MARGIN: Duration = Duration::from_secs(60);

/// The most alerts one pass claims, one at a time, each with its own lease.
pub const ALERTS_PER_PASS: usize = 20;

const HOUR: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AlertsError {
    #[error(transparent)]
    Address(#[from] EmailAddressError),
    #[error(
        "this control plane sends no mail: alerts are in the activity log (`weft activity`); its operator sets \
         WEFT_SMTP_URL and WEFT_ALERTS_FROM to mail them"
    )]
    NoMail,
    #[error("a team names {MOST_ALERT_ADDRESSES} addresses at most: remove one first (`weft alerts remove`)")]
    TooMany,
    #[error(
        "Weft mails an address that has not agreed to it only so often, and {address} was mailed lately: name it \
         again {wait}",
        address = .0,
        wait = in_words(.1)
    )]
    TooSoon(EmailAddress, Duration),
    #[error(
        "a team has {CONFIRMATIONS_BY_TEAM} confirmation mails sent a day at most, and yours has: name {address} {wait}",
        address = .0,
        wait = in_words(.1)
    )]
    TeamSpent(EmailAddress, Duration),
    #[error(
        "the confirmation mail to {address} was not sent ({why}): run `weft alerts add {address}` again {when} to send \
         another",
        address = .0,
        why = .1,
        // A mail the relay turned away was still sent to it, and counts; one that never left does not.
        when = if matches!(.1, MailerError::Refused(_)) { in_words(&CONFIRMATION_COOLDOWN) } else { "now".to_owned() }
    )]
    NotMailed(EmailAddress, MailerError),
    #[error("{0}")]
    Store(#[from] AlertStoreError),
}

/// "in 7 minutes", "in 23 hours": rounded up, so naming it then is not too soon.
fn in_words(wait: &Duration) -> String {
    match wait.as_secs().div_ceil(60) {
        0 | 1 => "in a minute".to_owned(),
        minutes if minutes < 120 => format!("in {minutes} minutes"),
        minutes => format!("in {} hours", minutes.div_ceil(60)),
    }
}

/// What naming an address did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// A link to confirm it was mailed to it.
    Mailed,
    /// It was confirmed already: nothing was sent.
    AlreadyConfirmed,
}

/// What a pass over the outbox did, for the control plane's log.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Delivered {
    /// Mails sent.
    pub mails: usize,
    /// Alerts every address was mailed.
    pub sent: usize,
    /// Alerts not mailed for the team's hourly cap.
    pub held: usize,
    /// Alerts to be tried again, with why.
    pub retrying: Vec<String>,
    /// Alerts given up a day after they were raised.
    pub gave_up: usize,
    /// Alerts let go of as their lease ran short, to be claimed again.
    pub let_go: usize,
}

/// The ports alerts need. `mailer` is `None` on a control plane that sends no mail.
#[derive(Debug)]
pub struct Alerts<'a, S: ?Sized, M: ?Sized, T: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub mailer: Option<&'a M>,
    pub tokens: &'a T,
    pub clock: &'a C,
    /// Where browsers reach the control plane, for the links mails carry.
    pub public_url: &'a str,
}

impl<S, M, T, C> Alerts<'_, S, M, T, C>
where
    S: AlertStore + ?Sized,
    M: Mailer + ?Sized,
    T: Tokens + ?Sized,
    C: Clock + ?Sized,
{
    /// Names `address` for `team`'s alerts and mails it a link to confirm, good for a day; naming an address that
    /// waits mails it a new link, and the old one works no more. Only so often: this is the one mail a team can have
    /// sent to someone who agreed to nothing.
    pub async fn add(&self, team: &TeamId, address: &str) -> Result<Named, AlertsError> {
        let address = EmailAddress::parse(address)?;
        let mailer = self.mailer.ok_or(AlertsError::NoMail)?;
        let token = self.tokens.issue();
        let now = self.clock.now();
        let digest = self.tokens.digest(&token);
        match self.store.add_address(team, &address, &digest, now, now.plus(CONFIRM_WITHIN)).await? {
            AddedAddress::AlreadyConfirmed => Ok(Named::AlreadyConfirmed),
            AddedAddress::TooMany => Err(AlertsError::TooMany),
            AddedAddress::TooSoon(ConfirmationWait::Address(next)) => {
                Err(AlertsError::TooSoon(address, next.since(now)))
            }
            AddedAddress::TooSoon(ConfirmationWait::Team(next)) => {
                Err(AlertsError::TeamSpent(address, next.since(now)))
            }
            AddedAddress::Waiting => {
                // ast-grep-ignore: secret-in-an-address (mailed to the address it proves, which it is good for alone)
                let link = format!("{}/alerts/confirm?token={token}", self.public_url.trim_end_matches('/'));
                let mail = confirmation_mail(&address, team, &link);
                // Counted by `add_address` (`ConfirmationsSent`).
                // ast-grep-ignore: mail-sent-uncounted
                let Err(error) = mailer.send(&mail).await else { return Ok(Named::Mailed) };
                // One the relay refused reached it: it counts, or a team could have the operator's relay turn away
                // mail without end. One that never left is nobody's to wait for.
                if matches!(error, MailerError::Unavailable(_)) {
                    self.store.forget_confirmation(team, &address, now).await?;
                }
                Err(AlertsError::NotMailed(address, error))
            }
        }
    }

    /// The team and address a link's token would confirm, while it still may.
    pub async fn confirming(&self, token: &str) -> Result<Option<(TeamId, EmailAddress)>, AlertsError> {
        Ok(self.store.waiting(&self.tokens.digest(token), self.clock.now()).await?)
    }

    /// Confirms the address a link's token is for, once.
    pub async fn confirm(&self, token: &str) -> Result<Option<(TeamId, EmailAddress)>, AlertsError> {
        Ok(self.store.confirm(&self.tokens.digest(token), self.clock.now()).await?)
    }

    /// Stops mailing `address`, whether it was confirmed or waits; whether the team named it.
    pub async fn remove(&self, team: &TeamId, address: &str) -> Result<bool, AlertsError> {
        let address = EmailAddress::parse(address)?;
        Ok(self.store.remove_address(team, &address).await?)
    }

    pub async fn list(&self, team: &TeamId) -> Result<Vec<AlertAddress>, AlertsError> {
        Ok(self.store.addresses(team).await?)
    }

    /// The team's defaults for production uptime mail (decision 0197).
    pub async fn settings(&self, team: &TeamId) -> Result<TeamAlertSettings, AlertsError> {
        Ok(self.store.team_alert_settings(team).await?)
    }

    /// Keeps the team's defaults for production uptime mail.
    pub async fn set_settings(
        &self,
        team: &TeamId,
        downtime_alert_delay_seconds: Option<u64>,
        pause_alerts_during_deploy: Option<bool>,
    ) -> Result<TeamAlertSettings, AlertsError> {
        let mut settings = self.store.team_alert_settings(team).await?;
        if let Some(seconds) = downtime_alert_delay_seconds {
            settings.downtime_alert_delay = clamp_downtime_delay(seconds);
        }
        if let Some(pause) = pause_alerts_during_deploy {
            settings.pause_alerts_during_deploy = pause;
        }
        self.store.set_team_alert_settings(team, &settings).await?;
        Ok(settings)
    }

    /// Mails the alerts that are due, each claimed under its own lease: to each confirmed address it has not been
    /// mailed to, while the lease has `SEND_MARGIN` left and the team is under its hourly cap.
    pub async fn deliver(&self) -> Result<Delivered, AlertsError> {
        let mut delivered = Delivered::default();
        let Some(mailer) = self.mailer else { return Ok(delivered) };
        for _ in 0..ALERTS_PER_PASS {
            let claimed_at = self.clock.now();
            let Some(alert) = self.store.claim_alerts(claimed_at, ALERT_LEASE, 1).await?.pop() else { break };
            // One team's alert that could not be seen through waits out its lease; the others are still theirs to have.
            if let Err(error) = self.see_through(mailer, &alert, claimed_at, &mut delivered).await {
                delivered.retrying.push(format!("{}: {error}", alert.entry.what));
            }
        }
        Ok(delivered)
    }

    /// Mails one claimed alert and ends its claim.
    async fn see_through(
        &self,
        mailer: &M,
        alert: &Alert,
        claimed_at: Timestamp,
        delivered: &mut Delivered,
    ) -> Result<(), AlertsError> {
        let Some(end) = self.mail(mailer, alert, claimed_at, delivered).await? else {
            delivered.let_go += 1;
            return Ok(());
        };
        match end {
            AlertEnd::Sent => delivered.sent += 1,
            AlertEnd::Held => delivered.held += 1,
            AlertEnd::GaveUp => delivered.gave_up += 1,
            AlertEnd::Retry(_) => {}
        }
        self.store.end_alert(alert, end).await?; // conditional-write-dropped: claim already ended or retaken under another turn; this pass already counted Sent/Held/GaveUp/Retry
        Ok(())
    }

    /// Mails one claimed alert and says how its claim ends, or `None` when it is let go of (its lease ran short, or the
    /// store holds the claim no more).
    async fn mail(
        &self,
        mailer: &M,
        alert: &Alert,
        claimed_at: Timestamp,
        delivered: &mut Delivered,
    ) -> Result<Option<AlertEnd>, AlertsError> {
        let raised = alert.entry.at;
        if claimed_at > raised.plus(GIVE_UP_AFTER) {
            return Ok(Some(AlertEnd::GaveUp));
        }
        let team = &alert.entry.team;
        let to: Vec<EmailAddress> = self
            .store
            .addresses(team)
            .await?
            .into_iter()
            .filter(|named| named.confirmed() && !alert.sent_to.contains(&named.address))
            .map(|named| named.address)
            .collect();
        let lease_ends = claimed_at.plus(ALERT_LEASE);
        let mut failed = None;
        for address in to {
            let now = self.clock.now();
            if now.plus(SEND_MARGIN) >= lease_ends {
                return Ok(None);
            }
            if self.store.mails_since(team, now.minus(HOUR)).await? >= ALERTS_PER_HOUR {
                return Ok(Some(AlertEnd::Held));
            }
            if self.store.mails_since(team, now.minus(ALERT_BURST_WINDOW)).await? >= ALERTS_PER_BURST {
                self.maybe_burst_digest(mailer, alert, now, delivered).await?;
                return Ok(Some(AlertEnd::Held));
            }
            // Counted by `mails_since` above, and `mailed` below.
            // ast-grep-ignore: mail-sent-uncounted
            match mailer.send(&alert_mail(&alert.entry, &address, self.public_url)).await {
                Ok(()) => {
                    delivered.mails += 1;
                    if !self.store.mailed(alert, &address, self.clock.now()).await? {
                        return Ok(None);
                    }
                }
                Err(error) => failed = Some(error),
            }
        }
        Ok(Some(match failed {
            None => {
                self.note_connection_incident(alert, claimed_at).await?;
                AlertEnd::Sent
            }
            Some(error) => {
                delivered.retrying.push(format!("{}: {error}", alert.entry.what));
                AlertEnd::after_failure(raised, alert.tries, self.clock.now())
            }
        }))
    }

    /// Remembers a mailed connection or uptime incident for flap cooldown / recovery gating (0196, 0197).
    async fn note_connection_incident(&self, alert: &Alert, at: Timestamp) -> Result<(), AlertsError> {
        let what = &alert.entry.what;
        if is_burst_digest(what) {
            return Ok(());
        }
        if is_connection_incident(what) {
            let Some(server) = incident_server(what) else { return Ok(()) };
            self.store.note_incident(&alert.entry.team, &server_incident_key(&server), at).await?;
            return Ok(());
        }
        if is_uptime_incident(what) {
            // Only a down mail gates recovery; noting recovery would extend the flap cooldown wrongly.
            if what.contains("'s production is back up") {
                return Ok(());
            }
            if let Some(project) = incident_project(what) {
                self.store.note_incident(&alert.entry.team, &uptime_incident_key(&project), at).await?;
            }
        }
        Ok(())
    }

    /// Once per burst window, mail a digest that further alerts were held (decision 0197). Noted before it is sent, so
    /// an address that refuses it is not tried again with each alert held, and those before it are not mailed again.
    async fn maybe_burst_digest(
        &self,
        mailer: &M,
        held: &Alert,
        now: Timestamp,
        delivered: &mut Delivered,
    ) -> Result<(), AlertsError> {
        let team = &held.entry.team;
        let last = self.store.last_incident(team, burst_digest_key()).await?;
        if last.is_some_and(|at| now.since(at) < ALERT_BURST_WINDOW) {
            return Ok(());
        }
        let entry = burst_digest_entry(team.clone(), now, &held.entry.what);
        let to: Vec<EmailAddress> = self
            .store
            .addresses(team)
            .await?
            .into_iter()
            .filter(|named| named.confirmed())
            .map(|named| named.address)
            .collect();
        // Digest mails skip `mailed()` so they do not inflate the burst counter; the incident key gates once.
        self.store.note_incident(team, burst_digest_key(), now).await?;
        for address in to {
            // Counted by `last_incident` above: once a burst's window, to those who agreed.
            // ast-grep-ignore: mail-sent-uncounted
            match mailer.send(&alert_mail(&entry, &address, self.public_url)).await {
                Ok(()) => delivered.mails += 1,
                Err(error) => delivered.retrying.push(format!("{}: {error}", entry.what)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "alerts_tests.rs"]
mod tests;
