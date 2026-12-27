//! Productions' spreads across a team's servers on Postgres (decision 0178, `specs/tla/Spreads.tla`): each change
//! runs under the pool's advisory lock (`crate::pool`), beside the placements and moves it is judged against, and a
//! drain, a booking, a retirement and a failover read and change spreads in their own transactions under the same
//! lock (`crate::pool`, `crate::moves`).

use weft_domain::{
    EnvTarget, Need, ProjectId, ServerId, Spread, SpreadEvent, SpreadMemory, SpreadPhase, SpreadStep, TeamId,
    Timestamp,
};
use weft_ports::{ServerStoreError, SpreadStore};

use crate::moves::{in_flight, under_way};
use crate::pool::{locked, locked_for, megabytes};
use crate::room::taken;
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// The columns a spread is read from, in `SpreadRow`'s order.
macro_rules! spread_columns {
    () => {
        "team, project, server, memory_mb, phase, made_at, left_at"
    };
}
pub(crate) use spread_columns;

pub(crate) type SpreadRow = (String, String, String, i64, String, i64, Option<i64>);

pub(crate) fn read(
    (team, project, server, memory_mb, phase, made_at, left_at): SpreadRow,
) -> Result<Spread, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("spreads", e));
    Ok(Spread {
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        server: ServerId::parse(&server).map_err(|e| bad(&e))?,
        memory_mb: u64::try_from(memory_mb).map_err(|e| bad(&e))?,
        phase: SpreadPhase::parse(&phase).ok_or_else(|| bad(&format!("phase {phase}")))?,
        made_at: timestamp(made_at),
        left_at: left_at.map(timestamp),
    })
}

/// The phase of the spread of `project`'s production on `server`, read in `tx`: `None` for another environment, which
/// has no spreads.
pub(crate) async fn spread_there(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
    server: &ServerId,
) -> Result<Option<SpreadPhase>, ServerStoreError> {
    if environment != EnvTarget::Production {
        return Ok(None);
    }
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM spreads WHERE project = $1 AND server = $2")
            .bind(project.as_str())
            .bind(server.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    phase
        .map(|text| {
            SpreadPhase::parse(&text).ok_or_else(|| unavailable(corrupt("spreads", format!("phase {text}"))))
        })
        .transpose()
}

/// Keeps no spread of `project` on `server` any more, in `tx`: the failover makes it the home, or it only started.
pub(crate) async fn gone(
    tx: &mut Tx,
    project: &ProjectId,
    server: &ServerId,
) -> Result<(), ServerStoreError> {
    sqlx::query("DELETE FROM spreads WHERE project = $1 AND server = $2")
        .bind(project.as_str())
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// What a drain of `server` does to its spreads, in the drain's transaction: a starting one ends at once, a serving
/// one leaves.
pub(crate) async fn drain(tx: &mut Tx, server: &ServerId) -> Result<(), ServerStoreError> {
    sqlx::query("DELETE FROM spreads WHERE server = $1 AND phase = 'starting'")
        .bind(server.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query(
        "UPDATE spreads SET phase = 'leaving', left_at = NULL WHERE server = $1 AND phase = 'serving'",
    )
    .bind(server.as_str())
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// The phases of a spread whose memory a deploy changes: one that leaves keeps what it has.
macro_rules! counts {
    () => {
        "phase IN ('starting', 'serving')"
    };
}
pub(crate) use counts;

/// The spreads that start or serve of the app, and the room beside each, read under the pool's lock. A preview has none.
pub(crate) async fn counting(
    tx: &mut Tx,
    project: &ProjectId,
    environment: EnvTarget,
) -> Result<Vec<SpreadMemory>, ServerStoreError> {
    if environment != EnvTarget::Production {
        return Ok(Vec::new());
    }
    let rows: Vec<(String, bool, i64, bool, Option<i64>)> = sqlx::query_as(concat!(
        "WITH its AS (SELECT * FROM spreads WHERE project = $1 AND ",
        counts!(),
        ") SELECT its.server, its.phase = 'serving', its.memory_mb, COALESCE(t.takes_memory, false), \
         (t.memory_mb - ",
        taken!("its.server"),
        ")::bigint FROM its LEFT JOIN servers t ON t.id = its.server ORDER BY its.server"
    ))
    .bind(project.as_str())
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("spreads", e));
    Ok(readable(rows, |(server, serves, aside, takes_memory, free)| {
        Ok::<_, ServerStoreError>(SpreadMemory {
            server: ServerId::parse(&server).map_err(|e| bad(&e))?,
            serves,
            aside_mb: u64::try_from(aside).map_err(|e| bad(&e))?,
            takes_memory,
            free_mb: free.map(|mb| u64::try_from(mb).unwrap_or(0)),
        })
    }))
}

/// Does what a deploy changes of `project`'s spreads, in the step that changes what its home has set aside.
pub(crate) async fn take(
    tx: &mut Tx,
    project: &ProjectId,
    steps: &[SpreadStep],
) -> Result<(), ServerStoreError> {
    for step in steps {
        match step {
            SpreadStep::Gets { server, memory_mb } => {
                sqlx::query("UPDATE spreads SET memory_mb = $3 WHERE project = $1 AND server = $2")
                    .bind(project.as_str())
                    .bind(server.as_str())
                    .bind(megabytes(*memory_mb))
                    .execute(&mut **tx)
                    .await
                    .map_err(unavailable)?;
            }
            SpreadStep::Ends { server, served: false, .. } => gone(tx, project, server).await?,
            SpreadStep::Ends { server, served: true, .. } => {
                sqlx::query(
                    "UPDATE spreads SET phase = 'leaving', left_at = NULL WHERE project = $1 AND server = $2",
                )
                .bind(project.as_str())
                .bind(server.as_str())
                .execute(&mut **tx)
                .await
                .map_err(unavailable)?;
            }
        }
    }
    Ok(())
}

/// What `spread` sets aside if it may start, its home's placement holding `home_mb`, read under the pool's lock: what
/// the app needs on its server, by whether the agent there takes figures as this statement reads it. It may start where
/// its server is active, the spread's team's as its home's is, and calling, gives the app no less than its home has, and
/// has room for it beside what is placed, booked and spread there (any room while its agent has not said its memory); no
/// move of the app is in flight, none is under way onto or off its server, and the app has no spread there.
async fn may_set_aside(
    tx: &mut Tx,
    spread: &Spread,
    (home, home_mb): (&str, u64),
    cutoff: Timestamp,
) -> Result<Option<i64>, ServerStoreError> {
    let need = Need::running_with(EnvTarget::Production, home_mb);
    sqlx::query_scalar(concat!(
        "SELECT needed.mb FROM servers t JOIN servers h ON h.id = $3 \
         CROSS JOIN LATERAL (SELECT CASE WHEN t.takes_memory THEN $6::bigint ELSE $7::bigint END AS mb) needed \
         WHERE t.id = $2 AND t.team = $4 AND h.team = $4 AND t.standing = 'active' AND t.last_seen > $5 \
         AND needed.mb IS NOT NULL AND (t.memory_mb IS NULL OR needed.mb + ",
        taken!("$2"),
        " <= t.memory_mb) \
         AND NOT EXISTS (SELECT 1 FROM moves WHERE (",
        in_flight!(),
        " AND project = $1 AND environment = 'production') OR (",
        under_way!(),
        " AND (from_server = $2 OR to_server = $2))) \
         AND NOT EXISTS (SELECT 1 FROM spreads WHERE project = $1 AND server = $2)"
    ))
    .bind(spread.project.as_str())
    .bind(spread.server.as_str())
    .bind(home)
    .bind(spread.team.as_str())
    .bind(millis(cutoff))
    .bind(need.never_less(true).map(megabytes))
    .bind(need.never_less(false).map(megabytes))
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)
}

impl SpreadStore for PgStores {
    async fn spread(&self, spread: Spread, cutoff: Timestamp) -> Result<bool, ServerStoreError> {
        let Some(mut tx) = locked_for(self, &spread.project).await? else { return Ok(false) };
        let home: Option<(String, i64)> = sqlx::query_as(
            "SELECT server, memory_mb FROM placements WHERE project = $1 AND environment = 'production'",
        )
        .bind(spread.project.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let memory_mb = match home.filter(|(server, _)| server != spread.server.as_str()) {
            Some((server, home_mb)) => {
                let home_mb = u64::try_from(home_mb).map_err(|e| unavailable(corrupt("placements", e)))?;
                may_set_aside(&mut tx, &spread, (&server, home_mb), cutoff).await?
            }
            None => None,
        };
        let Some(memory_mb) = memory_mb else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(false);
        };
        sqlx::query(concat!(
            "INSERT INTO spreads (",
            spread_columns!(),
            ") VALUES ($1, $2, $3, $4, 'starting', $5, NULL)"
        ))
        .bind(spread.team.as_str())
        .bind(spread.project.as_str())
        .bind(spread.server.as_str())
        .bind(memory_mb)
        .bind(millis(spread.made_at))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn advance_spread(
        &self,
        project: &ProjectId,
        server: &ServerId,
        event: SpreadEvent,
    ) -> Result<bool, ServerStoreError> {
        if !matches!(event, SpreadEvent::Serve | SpreadEvent::End | SpreadEvent::Gone) {
            return Ok(false);
        }
        let mut tx = locked(self).await?;
        let row: Option<(String, Option<i64>)> =
            sqlx::query_as("SELECT phase, left_at FROM spreads WHERE project = $1 AND server = $2")
                .bind(project.as_str())
                .bind(server.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let next = row
            .filter(|(_, left_at)| event != SpreadEvent::Gone || left_at.is_some())
            .and_then(|(phase, _)| SpreadPhase::parse(&phase))
            .and_then(|phase| phase.after(event));
        let (project, server) = (project.as_str(), server.as_str());
        match next {
            None => {
                tx.rollback().await.map_err(unavailable)?;
                return Ok(false);
            }
            Some(SpreadPhase::None) => {
                sqlx::query("DELETE FROM spreads WHERE project = $1 AND server = $2")
                    .bind(project)
                    .bind(server)
                    .execute(&mut *tx)
                    .await
            }
            Some(next) => {
                sqlx::query(
                    "UPDATE spreads SET phase = $3, left_at = NULL WHERE project = $1 AND server = $2",
                )
                .bind(project)
                .bind(server)
                .bind(next.as_str())
                .execute(&mut *tx)
                .await
            }
        }
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(true)
    }

    async fn names_left(
        &self,
        project: &ProjectId,
        server: &ServerId,
        at: Timestamp,
    ) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(
            "UPDATE spreads SET left_at = $3 WHERE project = $1 AND server = $2 AND phase = 'leaving' \
             AND left_at IS NULL",
        )
        .bind(project.as_str())
        .bind(server.as_str())
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(done.rows_affected() == 1)
    }

    async fn drop_on(&self, server: &ServerId, cutoff: Timestamp) -> Result<u32, ServerStoreError> {
        let mut tx = locked(self).await?;
        // As `fail_over` does: holding the server's row, an agent's call lands wholly before this read of whether it
        // is quiet or after its spreads are dropped.
        sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
            .bind(server.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let done = sqlx::query(
            "DELETE FROM spreads WHERE server = $1 \
             AND EXISTS (SELECT 1 FROM servers WHERE id = $1 AND last_seen <= $2)",
        )
        .bind(server.as_str())
        .bind(millis(cutoff))
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }

    async fn spreads(&self) -> Result<Vec<Spread>, ServerStoreError> {
        let rows: Vec<SpreadRow> = sqlx::query_as(concat!(
            "SELECT ",
            spread_columns!(),
            " FROM spreads ORDER BY made_at, project, server"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    async fn spreads_of(&self, projects: &[ProjectId]) -> Result<Vec<Spread>, ServerStoreError> {
        let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
        let rows: Vec<SpreadRow> = sqlx::query_as(concat!(
            "SELECT ",
            spread_columns!(),
            " FROM spreads WHERE project = ANY($1) ORDER BY made_at, project, server"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }

    async fn spreads_in(&self, team: &TeamId) -> Result<Vec<Spread>, ServerStoreError> {
        let rows: Vec<SpreadRow> = sqlx::query_as(concat!(
            "SELECT ",
            spread_columns!(),
            " FROM spreads WHERE team = $1 ORDER BY made_at, project, server"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, read))
    }
}
