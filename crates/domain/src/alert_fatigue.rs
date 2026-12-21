//! Alert email fatigue (decision 0196): debounce, coalesce, planned-upgrade suppression, flap cooldown, and
//! first-deploy ACME TLS grace — so operators are not mailed for every short blip.

use std::time::Duration;

use crate::ids::ServerId;
use crate::time::Timestamp;

/// How long a server must stay quiet before its offline (or recovery) is mailed. The activity log still marks it
/// offline after [`crate::OFFLINE_AFTER`]; only the mail waits.
pub const OFFLINE_ALERT_AFTER: Duration = Duration::from_secs(240);

/// How long after a planned agent upgrade or restart offline and edge-standby mails are held.
pub const PLANNED_MAINTENANCE_GRACE: Duration = Duration::from_secs(180);

/// How long after a connection incident was mailed before another offline/recovery mail may go for that server.
pub const ALERT_FLAP_COOLDOWN: Duration = Duration::from_secs(20 * 60);

/// How long after a brand-new production goes live TLS/certificate failures do not raise a production-down mail.
pub const ACME_TLS_GRACE: Duration = Duration::from_secs(180);

/// When an offline alert may first be claimed, given the agent's last call that preceded the quiet period.
pub fn offline_alert_due(last_seen: Timestamp) -> Timestamp {
    last_seen.plus(OFFLINE_ALERT_AFTER)
}

/// Whether `now` is still inside a planned-maintenance window that began at `since`.
pub fn in_planned_maintenance(since: Timestamp, now: Timestamp) -> bool {
    now.since(since) < PLANNED_MAINTENANCE_GRACE
}

/// Whether a connection incident may be mailed: none mailed yet, or the cooldown since `last_mailed` has passed.
pub fn flap_allows(last_mailed: Option<Timestamp>, now: Timestamp) -> bool {
    last_mailed.is_none_or(|at| now.since(at) >= ALERT_FLAP_COOLDOWN)
}

/// Whether `now` is still inside the first-deploy ACME TLS grace that began when production went live at `live_since`.
pub fn in_acme_tls_grace(live_since: Timestamp, now: Timestamp) -> bool {
    now.since(live_since) < ACME_TLS_GRACE
}

/// Whether a failed uptime check's reason is a TLS/certificate issuance failure (handshake, missing cert, name).
pub fn is_tls_issuance_failure(why: &str) -> bool {
    let lower = why.to_ascii_lowercase();
    lower.contains("certificate")
        || lower.contains("tls")
        || lower.contains("handshake")
        || lower.contains("ssl")
        || lower.contains("no certificate")
}

/// The cooldown key for a server's connection incidents (offline / back).
pub fn server_incident_key(server: &ServerId) -> String {
    format!("server:{server}")
}

/// The outbox / activity prefix used to find and withdraw a deferred offline alert for `server`.
pub fn offline_alert_prefix(server: &ServerId) -> String {
    format!("{server} went offline")
}

/// Words for a deferred offline mail: the offline entry alone, or coalesced with a lost edge standby.
pub fn coalesce_offline(
    offline_what: &str,
    offline_why: &str,
    edge_standby_lost: Option<(String, String)>,
) -> (String, String) {
    match edge_standby_lost {
        None => (offline_what.to_owned(), offline_why.to_owned()),
        Some((edge_what, edge_why)) => {
            (format!("{offline_what}; {edge_what}"), format!("{offline_why}; {edge_why}"))
        }
    }
}

/// Words for a recovery mail: the back-online entry alone, or coalesced with an edge standby restored.
pub fn coalesce_recovery(
    back_what: &str,
    back_why: &str,
    edge_standby_restored: Option<(String, String)>,
) -> (String, String) {
    match edge_standby_restored {
        None => (back_what.to_owned(), back_why.to_owned()),
        Some((edge_what, edge_why)) => {
            (format!("{back_what}; {edge_what}"), format!("{back_why}; {edge_why}"))
        }
    }
}

/// Whether an activity/outbox line is a server connection incident that starts the flap cooldown when mailed.
pub fn is_connection_incident(what: &str) -> bool {
    what.contains(" went offline") || what.contains(" is back online")
}

/// The server id embedded in a connection-incident `what`, when it is one.
pub fn incident_server(what: &str) -> Option<ServerId> {
    let id = what.split_whitespace().next()?;
    ServerId::parse(id).ok()
}

#[cfg(test)]
#[path = "alert_fatigue_tests.rs"]
mod tests;
