//! The uptime check that tells its team nothing, which is nearly every one, kept in one statement (decision 0055):
//! production was up and still is, or was down and still is. What it does to the standing is what
//! `UptimeStanding::apply` says, held to it by a generated test (`tests_uptime.rs`).
//!
//! It takes no advisory lock. It and the transaction in `uptime.rs` wait for each other at the project's row of
//! `uptime_standing`, which both lock before any check: whichever is second looks at the row again as the first left
//! it (`specs/tla/Uptime.tla`).

use weft_domain::{Check, DOWN_AFTER, KEPT_OUTAGES, KEPT_UPTIME_CHECKS, ProjectId};
use weft_ports::UptimeStoreError;

use crate::connections::Connections;
use crate::millis;
use crate::uptime::{answer, signed, unavailable};

/// `$7` is whether the check found production up. Everything reads from `moved`, so where the standing does not move,
/// nothing is written.
const KEEP: &str = "\
    WITH moved AS (\
        UPDATE uptime_standing SET \
            fails = CASE WHEN $7 THEN 0 ELSE fails + 1 END, \
            failing_since = CASE WHEN $7 THEN NULL ELSE COALESCE(failing_since, $3) END, \
            last_minute = $2, \
            ever_healthy = ever_healthy OR $7 \
        WHERE project = $1 AND last_minute < $2 \
            AND CASE WHEN $7 THEN NOT down ELSE down OR fails + 1 < $8 END \
        RETURNING project), \
    kept AS (\
        INSERT INTO uptime_checks (project, minute, at, status, why, took_ms) \
        SELECT project, $2, $3, $4, $5, $6 FROM moved \
        ON CONFLICT (project, minute) DO UPDATE SET at = EXCLUDED.at, status = EXCLUDED.status, \
            why = EXCLUDED.why, took_ms = EXCLUDED.took_ms WHERE uptime_checks.at IS NULL), \
    old_checks AS (\
        DELETE FROM uptime_checks WHERE project = (SELECT project FROM moved) AND minute < $9), \
    old_outages AS (\
        DELETE FROM uptime_outages WHERE project = (SELECT project FROM moved) AND ended < $10) \
    SELECT EXISTS (SELECT 1 FROM moved)";

/// Keeps `check` if it changes nothing its team is told of. False where it does not fit, with nothing written: the first
/// check of a project, one that takes production down or up, and one no newer than the newest applied.
pub(crate) async fn keep(
    pool: &Connections,
    project: &ProjectId,
    check: &Check,
) -> Result<bool, UptimeStoreError> {
    let (status, why) = answer(&check.found);
    sqlx::query_scalar(KEEP)
        .bind(project.as_str())
        .bind(signed(check.minute))
        .bind(millis(check.at))
        .bind(status)
        .bind(why)
        .bind(signed(check.found.took_ms()))
        .bind(check.found.is_up())
        .bind(i64::from(DOWN_AFTER))
        .bind(millis(check.at.minus(KEPT_UPTIME_CHECKS)))
        .bind(millis(check.at.minus(KEPT_OUTAGES)))
        .fetch_one(pool)
        .await
        .map_err(unavailable)
}
