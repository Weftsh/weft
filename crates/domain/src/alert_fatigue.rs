//! Alert email fatigue (decisions 0196, 0197): debounce, coalesce, planned-upgrade suppression, flap cooldown,
//! first-deploy ACME TLS grace, deploy grace for uptime, and uptime incident keys — so operators are not mailed
//! for every short blip.

use std::time::Duration;

use crate::ids::{ProjectId, ServerId};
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

/// How long after a production deploy or cutover a production-down mail waits when deploy-pause is on
/// (decision 0197): building, or a fresh Ready revision, is expected to blip.
pub const DEPLOY_ALERT_GRACE: Duration = Duration::from_secs(180);

/// Team default: continuous downtime before a production-down mail is due (decision 0197).
pub const DEFAULT_DOWNTIME_ALERT_DELAY: Duration = Duration::from_secs(300);

/// Shortest and longest downtime delays an operator may set (one minute to one hour).
pub const MIN_DOWNTIME_ALERT_DELAY: Duration = Duration::from_secs(60);
pub const MAX_DOWNTIME_ALERT_DELAY: Duration = Duration::from_secs(60 * 60);

/// Rolling window for the per-team burst cap on outbound alert mails (decision 0197).
pub const ALERT_BURST_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Most individual alert mails a team may receive in [`ALERT_BURST_WINDOW`]; overflow is held, with one digest.
pub const ALERTS_PER_BURST: usize = 10;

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

/// The cooldown / mailed-down key for a project's uptime incidents (decision 0197).
pub fn uptime_incident_key(project: &ProjectId) -> String {
    format!("uptime:{project}")
}

/// The key that remembers a burst-cap digest was mailed for a team in the current window.
pub fn burst_digest_key() -> &'static str {
    "alert-burst"
}

/// When a deferred production-down mail may first be claimed: after the configured continuous-downtime delay
/// from the first failed check of the streak.
pub fn downtime_alert_due(failing_since: Timestamp, delay: Duration) -> Timestamp {
    failing_since.plus(delay)
}

/// Clamps a configured downtime delay into the allowed range.
pub fn clamp_downtime_delay(seconds: u64) -> Duration {
    let delay = Duration::from_secs(seconds);
    if delay < MIN_DOWNTIME_ALERT_DELAY {
        MIN_DOWNTIME_ALERT_DELAY
    } else if delay > MAX_DOWNTIME_ALERT_DELAY {
        MAX_DOWNTIME_ALERT_DELAY
    } else {
        delay
    }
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

/// Whether an activity/outbox line is a production uptime incident (decision 0197).
pub fn is_uptime_incident(what: &str) -> bool {
    what.contains("'s production is down") || what.contains("'s production is back up")
}

/// Whether `what` is the burst-cap digest notice.
pub fn is_burst_digest(what: &str) -> bool {
    what.contains("further alerts held")
}

/// The server id embedded in a connection-incident `what`, when it is one.
pub fn incident_server(what: &str) -> Option<ServerId> {
    let id = what.split_whitespace().next()?;
    ServerId::parse(id).ok()
}

/// The project id embedded in an uptime-incident `what` as `[prj_…]`, when it is one.
pub fn incident_project(what: &str) -> Option<ProjectId> {
    let start = what.find('[')?;
    let end = what[start + 1..].find(']')?;
    ProjectId::parse(&what[start + 1..start + 1 + end]).ok()
}

/// Words for the one digest mailed when a team hits the burst cap (decision 0197).
pub fn burst_digest_entry(
    team: crate::ids::TeamId,
    at: Timestamp,
    held_what: &str,
) -> crate::activity::Activity {
    crate::activity::Activity {
        team,
        at,
        by: "weft".to_owned(),
        what: "further alerts held (rate limit)".to_owned(),
        why: format!(
            "this team was mailed {ALERTS_PER_BURST} alerts in fifteen minutes; later ones stay in the activity \
             log only until the window ends (including: {held_what})"
        ),
        done: true,
    }
}

#[cfg(test)]
#[path = "alert_fatigue_tests.rs"]
mod tests;
