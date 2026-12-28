//! The agent rollout (decision 0069): one row with a revision, saved by compare-and-set in one transaction with
//! the rows of the servers that took its release. The `UPDATE ... WHERE revision = $n` takes the row's lock, so
//! a second save from the same read waits for the first, then finds the revision moved on and changes nothing.

use std::collections::BTreeMap;

use sqlx::{Postgres, Transaction};
use weft_domain::{Health, Rollout, ServerId, Stage, Taken, TeamId};
use weft_ports::{RolloutStore, RolloutStoreError, TellsOfRollout, Word};

use crate::gathered::{self, gathered};
use crate::{PgStores, corrupt, readable};

fn unavailable(error: impl std::fmt::Display) -> RolloutStoreError {
    RolloutStoreError::Unavailable(error.to_string())
}

fn bad(what: impl std::fmt::Display) -> RolloutStoreError {
    unavailable(corrupt("agent_rollouts", what))
}

fn signed(n: u64) -> Result<i64, RolloutStoreError> {
    i64::try_from(n).map_err(|_| unavailable("a time beyond what Postgres keeps"))
}

fn unsigned(n: i64) -> Result<u64, RolloutStoreError> {
    u64::try_from(n).map_err(|_| bad(format!("time {n}")))
}

/// The release going out, with the servers that took it.
pub(crate) const CURRENT: &str = concat!(
    "SELECT revision, version, stage, halted, halted_because, started_at, finished_at, stage_at, ",
    gathered!(
        "r.server, COALESCE(r.team, s.team), r.previous, r.taken_at, r.health, r.healthy_at, r.detail",
        "agent_rollout_servers r LEFT JOIN servers s ON s.id = r.server",
        "r.server"
    ),
    " FROM agent_rollouts WHERE id = 1"
);

type HeadRow = (i64, String, String, bool, Option<String>, i64, Option<i64>, Option<i64>, Option<String>);
type ServerRow = (String, Option<String>, String, i64, Option<String>, Option<i64>, Option<String>);

/// Each column of the servers that took the release, for one `UNNEST`.
#[derive(Default)]
struct Columns<'a> {
    servers: Vec<&'a str>,
    teams: Vec<&'a str>,
    previous: Vec<&'a str>,
    at: Vec<i64>,
    health: Vec<Option<&'static str>>,
    healthy_at: Vec<Option<i64>>,
    detail: Vec<Option<&'a str>>,
}

impl<'a> Columns<'a> {
    fn of(taken: &'a BTreeMap<ServerId, Taken>) -> Result<Self, RolloutStoreError> {
        let mut columns = Self::default();
        for (server, t) in taken {
            columns.servers.push(server.as_str());
            columns.teams.push(t.team.as_str());
            columns.previous.push(&t.previous);
            columns.at.push(signed(t.at)?);
            columns.health.push(t.health.map(Health::as_str));
            columns.healthy_at.push(t.healthy_at.map(signed).transpose()?);
            columns.detail.push(t.detail.as_deref());
        }
        Ok(columns)
    }
}

impl RolloutStore for PgStores {
    async fn current(&self) -> Result<Option<(Rollout, u64)>, RolloutStoreError> {
        // One row, which has every server's in it: asked for as all, so that `cargo xtask check` goes on listing who asks.
        let mut read: Vec<HeadRow> =
            sqlx::query_as(CURRENT).fetch_all(&self.pool).await.map_err(unavailable)?;
        let Some(head) = read.pop() else { return Ok(None) };
        let (revision, version, stage, halted, halted_because, started_at, finished_at, stage_at, taken) =
            head;
        let rows: Vec<ServerRow> = gathered::rows(taken.as_deref()).map_err(bad)?;
        // Written by the release before this one, of a server the registry no longer knows: it calls in no more.
        let known =
            rows.into_iter().filter_map(|(server, team, previous, at, health, healthy_at, detail)| {
                Some((server, team?, previous, at, health, healthy_at, detail))
            });
        // A server whose health does not read is one the rollout still waits to hear from.
        let taken: BTreeMap<_, _> =
            readable(known, |(server, team, previous, at, health, healthy_at, detail)| {
                let health: Option<String> = health;
                let health = health.as_deref().and_then(Health::parse);
                let (server, team) =
                    (ServerId::parse(&server).map_err(bad)?, TeamId::parse(&team).map_err(bad)?);
                let (at, healthy_at) = (unsigned(at)?, healthy_at.map(unsigned).transpose()?);
                Ok::<_, RolloutStoreError>((server, Taken { team, previous, at, health, healthy_at, detail }))
            })
            .into_iter()
            .collect();
        let stage = Stage::parse(&stage).ok_or_else(|| bad(format!("stage {stage}")))?;
        let started_at = unsigned(started_at)?;
        // The release before this one starts a rollout over the last and leaves these columns: a time before it began
        // is the last one's.
        let of_this = |at: Option<i64>| {
            Ok::<_, RolloutStoreError>(at.map(unsigned).transpose()?.filter(|at| *at >= started_at))
        };
        let finished_at = of_this(finished_at)?;
        let mut rollout =
            Rollout::from_parts(version, stage, halted, halted_because, started_at, finished_at, taken);
        rollout.stage_at = of_this(stage_at)?;
        Ok(Some((rollout, unsigned(revision)?)))
    }

    async fn save(&self, rollout: &Rollout, revision: Option<u64>) -> Result<Option<u64>, RolloutStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let saved = write(&mut tx, rollout, revision).await;
        end(tx, saved).await
    }
}

impl TellsOfRollout<PgStores> for PgStores {
    async fn save_telling(
        &self,
        _: &PgStores,
        rollout: &Rollout,
        revision: Option<u64>,
        word: &Word,
    ) -> Result<Option<u64>, RolloutStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let mut saved = write(&mut tx, rollout, revision).await;
        if let Ok(Some(_)) = saved
            && let Err(error) = crate::tells::say(&mut tx, word).await
        {
            saved = Err(unavailable(error));
        }
        end(tx, saved).await
    }
}

/// Keeps what `tx` holds if the rollout was `saved` in it. Otherwise it is undone here, not left to the drop: the
/// rollout's row may be locked until it is.
async fn end(
    tx: Transaction<'static, Postgres>,
    saved: Result<Option<u64>, RolloutStoreError>,
) -> Result<Option<u64>, RolloutStoreError> {
    match saved {
        Ok(Some(_)) => tx.commit().await.map_err(unavailable)?,
        Ok(None) | Err(_) => tx.rollback().await.map_err(unavailable)?,
    }
    saved
}

/// Writes `rollout` in `tx` over what was read at `revision`; `None` if another save came first.
async fn write(
    tx: &mut Transaction<'_, Postgres>,
    rollout: &Rollout,
    revision: Option<u64>,
) -> Result<Option<u64>, RolloutStoreError> {
    let Columns { servers, teams, previous, at, health, healthy_at, detail } = Columns::of(rollout.taken())?;
    let started_at = signed(rollout.started_at)?;
    let finished_at = rollout.finished_at.map(signed).transpose()?;
    let stage_at = rollout.stage_at.map(signed).transpose()?;
    let saved: Option<i64> = match revision {
        None => sqlx::query_scalar(
            "INSERT INTO agent_rollouts (id, revision, version, stage, halted, halted_because, started_at, \
             finished_at, stage_at) VALUES (1, 1, $1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING \
             RETURNING revision",
        ),
        Some(_) => sqlx::query_scalar(
            "UPDATE agent_rollouts SET revision = revision + 1, version = $1, stage = $2, halted = $3, \
             halted_because = $4, started_at = $5, finished_at = $6, stage_at = $7 \
             WHERE id = 1 AND revision = $8 RETURNING revision",
        ),
    }
    .bind(&rollout.version)
    .bind(rollout.stage.as_str())
    .bind(rollout.halted)
    .bind(rollout.halted_because.as_deref())
    .bind(started_at)
    .bind(finished_at)
    .bind(stage_at)
    .bind(revision.map(signed).transpose()?)
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let Some(saved) = saved else {
        return Ok(None);
    };
    sqlx::query("DELETE FROM agent_rollout_servers WHERE NOT (server = ANY($1::text[]))")
        .bind(&servers)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query(
        "INSERT INTO agent_rollout_servers (server, team, previous, taken_at, health, healthy_at, detail) \
         SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::bigint[], $5::text[], $6::bigint[], \
         $7::text[]) \
         ON CONFLICT (server) DO UPDATE SET team = EXCLUDED.team, previous = EXCLUDED.previous, \
         taken_at = EXCLUDED.taken_at, health = EXCLUDED.health, healthy_at = EXCLUDED.healthy_at, \
         detail = EXCLUDED.detail \
         WHERE (agent_rollout_servers.team, agent_rollout_servers.previous, agent_rollout_servers.taken_at, \
         agent_rollout_servers.health, agent_rollout_servers.healthy_at, agent_rollout_servers.detail) \
         IS DISTINCT FROM (EXCLUDED.team, EXCLUDED.previous, EXCLUDED.taken_at, EXCLUDED.health, \
         EXCLUDED.healthy_at, EXCLUDED.detail)",
    )
    .bind(&servers)
    .bind(&teams)
    .bind(&previous)
    .bind(&at)
    .bind(&health)
    .bind(&healthy_at)
    .bind(&detail)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(Some(unsigned(saved)?))
}

#[cfg(test)]
#[path = "rollouts_tests.rs"]
mod tests;
