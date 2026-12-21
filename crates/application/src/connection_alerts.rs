//! Shared deferral of server connection alert mails (decision 0196): activity is written by the caller; the outbox
//! waits for sustained quiet, planned-upgrade grace, flap cooldown, and edge coalescing.

use weft_domain::{
    Activity, ServerId, ServerRecord, Timestamp, coalesce_offline, coalesce_recovery, flap_allows,
    in_planned_maintenance, offline_alert_due, offline_alert_prefix, server_incident_key,
};
use weft_ports::{AlertStore, AlertStoreError, EdgeStore, RolloutStore, RolloutStoreError, ServerStoreError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ConnectionAlertError {
    #[error("{0}")]
    Unavailable(String),
}

impl From<AlertStoreError> for ConnectionAlertError {
    fn from(error: AlertStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ServerStoreError> for ConnectionAlertError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<RolloutStoreError> for ConnectionAlertError {
    fn from(error: RolloutStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Enqueues a deferred offline mail for `server`, or skips it under maintenance / flap cooldown.
pub(crate) async fn enqueue_offline<A, E, R>(
    activity: &A,
    edges: &E,
    rollouts: &R,
    server: &ServerRecord,
    entry: &Activity,
    last_seen: Timestamp,
    now: Timestamp,
) -> Result<(), ConnectionAlertError>
where
    A: AlertStore + ?Sized,
    E: EdgeStore + ?Sized,
    R: RolloutStore + ?Sized,
{
    if under_maintenance(rollouts, &server.id, now).await? {
        return Ok(());
    }
    let key = server_incident_key(&server.id);
    let last = activity.last_incident(&server.team, &key).await?;
    if !flap_allows(last, now) {
        return Ok(());
    }
    let edge = edge_standby_lost(edges, server).await?;
    let (what, why) = coalesce_offline(&entry.what, &entry.why, edge);
    let mail = Activity { what, why, ..entry.clone() };
    activity.enqueue_alert(mail, offline_alert_due(last_seen)).await?;
    Ok(())
}

/// After a recovery activity entry: withdraw a pending offline mail, or enqueue recovery if offline was mailed.
pub(crate) async fn enqueue_recovery<A, E, R>(
    activity: &A,
    edges: &E,
    rollouts: &R,
    server: &ServerRecord,
    entry: &Activity,
    since: Timestamp,
    now: Timestamp,
) -> Result<(), ConnectionAlertError>
where
    A: AlertStore + ?Sized,
    E: EdgeStore + ?Sized,
    R: RolloutStore + ?Sized,
{
    let prefix = offline_alert_prefix(&server.id);
    let withdrawn = activity.withdraw_unsent(&server.team, &prefix).await?;
    if withdrawn > 0 {
        return Ok(());
    }
    let key = server_incident_key(&server.id);
    let Some(mailed) = activity.last_incident(&server.team, &key).await? else {
        return Ok(());
    };
    if mailed < since {
        return Ok(());
    }
    if under_maintenance(rollouts, &server.id, now).await? {
        return Ok(());
    }
    let edge = edge_standby_restored(edges, server).await?;
    let (what, why) = coalesce_recovery(&entry.what, &entry.why, edge);
    let mail = Activity { what, why, ..entry.clone() };
    activity.enqueue_alert(mail, now).await?;
    Ok(())
}

async fn under_maintenance<R: RolloutStore + ?Sized>(
    rollouts: &R,
    server: &ServerId,
    now: Timestamp,
) -> Result<bool, ConnectionAlertError> {
    let Some((rollout, _)) = rollouts.current().await? else { return Ok(false) };
    let Some(taken) = rollout.taken().get(server) else { return Ok(false) };
    if taken.health.is_some() {
        return Ok(false);
    }
    let since = Timestamp::from_millis(taken.at.saturating_mul(1000));
    Ok(in_planned_maintenance(since, now))
}

async fn edge_standby_lost<E: EdgeStore + ?Sized>(
    edges: &E,
    server: &ServerRecord,
) -> Result<Option<(String, String)>, ConnectionAlertError> {
    let Some(edge) = edges.edge(&server.team).await? else { return Ok(None) };
    if !edge.on() {
        return Ok(None);
    }
    let loses_standby = edge.standby.as_ref() == Some(&server.id)
        || (edge.holder.as_ref() == Some(&server.id) && edge.standby.is_none());
    if !loses_standby {
        return Ok(None);
    }
    Ok(Some((
        format!("nothing stands by for the edge address {}", edge.address),
        format!("{} went offline", server.id),
    )))
}

async fn edge_standby_restored<E: EdgeStore + ?Sized>(
    edges: &E,
    server: &ServerRecord,
) -> Result<Option<(String, String)>, ConnectionAlertError> {
    let Some(edge) = edges.edge(&server.team).await? else { return Ok(None) };
    if !edge.on() {
        return Ok(None);
    }
    let Some(standby) = edge.standby.as_ref() else { return Ok(None) };
    Ok(Some((
        format!("{standby} stands by for the edge address {}", edge.address),
        format!("{} is back", server.id),
    )))
}

#[cfg(test)]
#[path = "connection_alerts_tests.rs"]
mod tests;
