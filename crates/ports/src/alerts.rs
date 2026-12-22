//! The addresses a team's alerts go to, and the outbox they are sent from (decision 0100,
//! `specs/tla/AlertOutbox.tla`).

use std::future::Future;
use std::time::Duration;

use weft_domain::{
    Activity, Alert, AlertAddress, AlertEnd, ConfirmationWait, EmailAddress, TeamAlertSettings, TeamId,
    Timestamp,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AlertStoreError {
    #[error("the alert store is unavailable: {0}")]
    Unavailable(String),
}

/// The outbox is written with the activity log: a producer that told its team through `record_alert` fails as the
/// log would have.
impl From<AlertStoreError> for crate::ActivityStoreError {
    fn from(error: AlertStoreError) -> Self {
        match error {
            AlertStoreError::Unavailable(why) => Self::Unavailable(why),
        }
    }
}

/// What naming an address did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddedAddress {
    /// Waiting for its token: new, or given a new token in place of the one it had.
    Waiting,
    /// Already confirmed: left as it was.
    AlreadyConfirmed,
    /// The team already names `MOST_ALERT_ADDRESSES`, and this is not one of them.
    TooMany,
    /// Nothing changed, a token it waits for still good: the team has had it, or too many others, mailed lately
    /// (`ConfirmationsSent`).
    TooSoon(ConfirmationWait),
}

/// The addresses and the outbox, kept beside the activity log so an alert is written with its entry.
///
/// Addresses, each team's apart:
/// - `add_address` names an address, waiting for the token whose digest it is given until `until`; naming one that
///   is waiting gives it the new token in place of its old one; one already confirmed is left as it is; a team holds
///   `MOST_ALERT_ADDRESSES` at most. Each that leaves an address waiting counts as one mail sent to it, whatever
///   becomes of the address after, and none is let past what `ConfirmationsSent` allows, of two at once either.
/// - `forget_confirmation` takes back the count of a mail that was never sent: the one `add_address` made at `at`.
/// - `waiting` is the address a digest names while it may still be confirmed; `confirm` confirms it, once: the token
///   works no more after.
/// - `remove_address` stops an address at once, its token with it; `addresses` lists a team's, oldest first.
///
/// The outbox:
/// - `record_alert` writes `entry` to its team's activity log and, when the team has a confirmed address, an alert
///   of it due at `entry.at`, both or neither.
/// - `enqueue_alert` writes only an outbox row due at `due` (decision 0196): the activity log was written earlier,
///   and the mail waits (offline debounce). Nothing when the team has no confirmed address.
/// - `withdraw_unsent` drops outbox rows for `team` whose `what` starts with `what_prefix` and that no address has
///   been mailed yet (a recovery inside the debounce window): how many it dropped.
/// - `note_incident` / `last_incident` keep when a connection incident for `incident_key` was last mailed, for the
///   flap cooldown (decision 0196).
/// - `claim_alerts` hands out up to `limit` alerts due at `now`, oldest first: waiting, past the time a failed send
///   set, or claimed under a lease that has run out. Each is leased until `now + lease` and counts the claim in
///   `tries`, the claim's token: `mailed` and `end_alert` are taken only from the claim the store still holds.
/// - `mailed` keeps that the alert was mailed to an address at a time, so no later claim mails it there again;
///   `mails_since` counts a team's alert mails since a time, within the last day (a store may forget older ones).
/// - `end_alert` ends a claim: sent, held and given up take the alert out of the outbox; a retry makes it wait until
///   its time.
pub trait AlertStore: Send + Sync {
    fn add_address(
        &self,
        team: &TeamId,
        address: &EmailAddress,
        digest: &str,
        at: Timestamp,
        until: Timestamp,
    ) -> impl Future<Output = Result<AddedAddress, AlertStoreError>> + Send;

    fn forget_confirmation(
        &self,
        team: &TeamId,
        address: &EmailAddress,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), AlertStoreError>> + Send;

    fn waiting(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<(TeamId, EmailAddress)>, AlertStoreError>> + Send;

    fn confirm(
        &self,
        digest: &str,
        now: Timestamp,
    ) -> impl Future<Output = Result<Option<(TeamId, EmailAddress)>, AlertStoreError>> + Send;

    fn remove_address(
        &self,
        team: &TeamId,
        address: &EmailAddress,
    ) -> impl Future<Output = Result<bool, AlertStoreError>> + Send;

    fn addresses(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<AlertAddress>, AlertStoreError>> + Send;

    fn record_alert(&self, entry: Activity) -> impl Future<Output = Result<(), AlertStoreError>> + Send;

    fn enqueue_alert(
        &self,
        entry: Activity,
        due: Timestamp,
    ) -> impl Future<Output = Result<(), AlertStoreError>> + Send;

    fn withdraw_unsent(
        &self,
        team: &TeamId,
        what_prefix: &str,
    ) -> impl Future<Output = Result<usize, AlertStoreError>> + Send;

    fn note_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), AlertStoreError>> + Send;

    fn last_incident(
        &self,
        team: &TeamId,
        incident_key: &str,
    ) -> impl Future<Output = Result<Option<Timestamp>, AlertStoreError>> + Send;

    /// The team's uptime alert defaults (decision 0197); missing row means the domain defaults.
    fn team_alert_settings(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<TeamAlertSettings, AlertStoreError>> + Send;

    /// Keeps the team's uptime alert defaults.
    fn set_team_alert_settings(
        &self,
        team: &TeamId,
        settings: &TeamAlertSettings,
    ) -> impl Future<Output = Result<(), AlertStoreError>> + Send;

    fn claim_alerts(
        &self,
        now: Timestamp,
        lease: Duration,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<Alert>, AlertStoreError>> + Send;

    fn mailed(
        &self,
        alert: &Alert,
        address: &EmailAddress,
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, AlertStoreError>> + Send;

    fn mails_since(
        &self,
        team: &TeamId,
        since: Timestamp,
    ) -> impl Future<Output = Result<usize, AlertStoreError>> + Send;

    fn end_alert(
        &self,
        alert: &Alert,
        end: AlertEnd,
    ) -> impl Future<Output = Result<bool, AlertStoreError>> + Send;
}
