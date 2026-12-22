//! The most servers a team without a plan may hold (decision 0087), counted in the transaction that keeps one more. A
//! server is held in one of three tables, or in two as it comes up: connected over SSH (`server_connections`), reserved
//! or made in a cloud (`cloud_servers`), and called in (`servers`).

use sqlx::{Postgres, Transaction};
use weft_domain::{NeedsPlan, ServerCap, TeamId};

/// Whether `team` may hold one more server than it does, judged against `cap`. From here to the end of `tx` no other
/// transaction judges the team's, so what this one then keeps is counted by the next. A caller that holds the cloud
/// accounts' lock too takes that one first.
pub(crate) async fn one_more(
    tx: &mut Transaction<'static, Postgres>,
    team: &TeamId,
    cap: Option<ServerCap>,
) -> Result<Result<(), NeedsPlan>, sqlx::Error> {
    let Some(cap) = cap else { return Ok(Ok(())) };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('servers:' || $1, 0))")
        .bind(team.as_str())
        .execute(&mut **tx)
        .await?;
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT id FROM servers WHERE team = $1 \
         UNION SELECT id FROM server_connections WHERE team = $1 \
         UNION SELECT id FROM cloud_servers WHERE team = $1) AS held \
         WHERE NOT EXISTS (SELECT 1 FROM servers WHERE servers.id = held.id AND standing = 'retired')",
    )
    .bind(team.as_str())
    .fetch_one(&mut **tx)
    .await?;
    Ok(cap.one_more(u64::try_from(held).unwrap_or(u64::MAX)))
}
