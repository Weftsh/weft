//! Each team's edge on Postgres (decision 0086, `specs/tla/EdgeAddress.tla`). A start and a change of holder and
//! standby each run in a transaction that holds the pool's advisory lock (`crate::pool`), under which every server's
//! standing changes, so the servers they name are judged as they stand at that moment. A team's edge lock is a
//! transaction-scoped advisory lock of its own, held by a transaction kept open until it is given back: one whose
//! connection is lost lets go of it with the connection.

use core::net::IpAddr;
use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{CloudKind, EdgeAsked, EdgeRecord, ServerId, TeamId, Timestamp};
use weft_ports::{EdgeOfEach, EdgeStore, EdgeWritten, ServerStoreError};

use crate::locks::PgLock;
use crate::pool::locked;
use crate::servers::unavailable;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns an edge is read from, in `EdgeRow`'s order.
macro_rules! edge_columns {
    () => {
        "team, cloud, address_id, address, region, holder, standby, revision, since, ending, \
         names_left, routes, read_at"
    };
}
pub(crate) use edge_columns;

pub(crate) type EdgeRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<Vec<String>>,
    Option<String>,
);

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

pub(crate) fn edge(
    (
        team,
        cloud,
        address_id,
        address,
        region,
        holder,
        standby,
        revision,
        since,
        ending,
        names_left,
        routes,
        read_at,
    ): EdgeRow,
) -> Result<EdgeRecord, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("edges", e));
    let named = |id: String| ServerId::parse(&id).map_err(|e| bad(&e));
    let server = |id: Option<String>| id.map(named).transpose();
    Ok(EdgeRecord {
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        cloud: CloudKind::parse(&cloud).map_err(|e| bad(&e))?,
        address_id,
        address: address.parse::<IpAddr>().map_err(|e| bad(&e))?,
        region,
        holder: server(holder)?,
        standby: server(standby)?,
        // One edge's own servers, not rows: with one left out, visitors would arrive at a server that lost its part.
        // ast-grep-ignore: list-read-fails-whole
        routes: routes.into_iter().flatten().map(named).collect::<Result<_, _>>()?,
        read_at: server(read_at)?,
        revision: u64::try_from(revision).map_err(|e| bad(&e))?,
        since: timestamp(since),
        ending: ending.map(timestamp),
        names_left: names_left.map(timestamp),
    })
}

/// What was asked of a provider, as its row holds it: team, label, cloud, when, the addresses held before, and the
/// address's id, itself and whether the team was told.
type AskedRow = (String, String, String, i64, Vec<String>, Option<String>, Option<String>, bool);

fn asked(
    (team, label, cloud, at, before, id, address, told): AskedRow,
) -> Result<EdgeAsked, ServerStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("edge_asked", e));
    let address = address.map(|address| address.parse::<IpAddr>().map_err(|e| bad(&e))).transpose()?;
    Ok(EdgeAsked {
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        cloud: CloudKind::parse(&cloud).map_err(|e| bad(&e))?,
        label,
        at: timestamp(at),
        before,
        made: id.zip(address),
        told,
    })
}

fn revision(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `routes` as its column holds them: in order, and null for none.
fn kept(routes: &BTreeSet<ServerId>) -> Option<Vec<&str>> {
    (!routes.is_empty()).then(|| routes.iter().map(ServerId::as_str).collect())
}

/// The first of `named` that does not stand active as `team`'s, read in `tx`.
async fn not_active(
    tx: &mut Tx,
    team: &TeamId,
    named: [Option<&ServerId>; 2],
) -> Result<Option<ServerId>, ServerStoreError> {
    let ids: Vec<&str> = named.iter().flatten().map(|id| id.as_str()).collect();
    let active: Vec<String> =
        sqlx::query_scalar("SELECT id FROM servers WHERE id = ANY($1) AND team = $2 AND standing = 'active'")
            .bind(&ids)
            .bind(team.as_str())
            .fetch_all(&mut **tx)
            .await
            .map_err(unavailable)?;
    Ok(named.into_iter().flatten().find(|id| !active.iter().any(|a| a == id.as_str())).cloned())
}

/// Gives up `tx` and says why: a refused write holds no row and no lock once it returns.
async fn refused(tx: Tx, why: EdgeWritten) -> Result<EdgeWritten, ServerStoreError> {
    tx.rollback().await.map_err(unavailable)?;
    Ok(why)
}

impl EdgeStore for PgStores {
    type EdgeLock = PgLock;

    async fn edge(&self, team: &TeamId) -> Result<Option<EdgeRecord>, ServerStoreError> {
        let row: Option<EdgeRow> =
            sqlx::query_as(concat!("SELECT ", edge_columns!(), " FROM edges WHERE team = $1"))
                .bind(team.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(edge).transpose()
    }

    async fn edges(&self) -> Result<Vec<EdgeRecord>, ServerStoreError> {
        let rows: Vec<EdgeRow> =
            sqlx::query_as(concat!("SELECT ", edge_columns!(), " FROM edges ORDER BY team"))
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, edge))
    }

    async fn edges_of(&self, teams: &[TeamId]) -> Result<EdgeOfEach, ServerStoreError> {
        let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
        let rows: Vec<EdgeRow> =
            sqlx::query_as(concat!("SELECT ", edge_columns!(), " FROM edges WHERE team = ANY($1)"))
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        let mut kept: BTreeMap<String, EdgeRow> = rows.into_iter().map(|row| (row.0.clone(), row)).collect();
        let asked: BTreeSet<&TeamId> = teams.iter().collect();
        // Not left out as an unread row of a list is: that would say the team has none.
        let each =
            asked.into_iter().map(|team| (team.clone(), kept.remove(team.as_str()).map(edge).transpose()));
        Ok(each.collect())
    }

    async fn start_edge(&self, record: &EdgeRecord) -> Result<EdgeWritten, ServerStoreError> {
        let mut tx = locked(self).await?;
        let there: Option<i64> = sqlx::query_scalar("SELECT revision FROM edges WHERE team = $1")
            .bind(record.team.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(unavailable)?;
        if there.is_some() {
            return refused(tx, EdgeWritten::Stale).await;
        }
        if let Some(id) =
            not_active(&mut tx, &record.team, [record.holder.as_ref(), record.standby.as_ref()]).await?
        {
            return refused(tx, EdgeWritten::NotActive(id)).await;
        }
        let row: EdgeRow = sqlx::query_as(concat!(
            "INSERT INTO edges (team, cloud, address_id, address, holder, standby, revision, since, ending, \
             region, routes) VALUES ($1, $2, $3, $4, $5, $6, 1, $7, NULL, $8, $9) RETURNING ",
            edge_columns!()
        ))
        .bind(record.team.as_str())
        .bind(record.cloud.as_str())
        .bind(&record.address_id)
        .bind(record.address.to_string())
        .bind(record.holder.as_ref().map(ServerId::as_str))
        .bind(record.standby.as_ref().map(ServerId::as_str))
        .bind(millis(record.since))
        .bind(record.region.as_deref())
        .bind(kept(&record.routes))
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(EdgeWritten::Done(edge(row)?.into()))
    }

    async fn choose_edge(
        &self,
        team: &TeamId,
        at: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let mut tx = locked(self).await?;
        let now: Option<(i64, Option<i64>)> =
            sqlx::query_as("SELECT revision, ending FROM edges WHERE team = $1 FOR UPDATE")
                .bind(team.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        if now != Some((revision(at), None)) {
            return refused(tx, EdgeWritten::Stale).await;
        }
        if let Some(id) = not_active(&mut tx, team, [holder, standby]).await? {
            return refused(tx, EdgeWritten::NotActive(id)).await;
        }
        let standby = standby.filter(|s| Some(*s) != holder);
        let row: EdgeRow = sqlx::query_as(concat!(
            "UPDATE edges SET holder = $2, standby = $3, names_left = NULL, revision = revision + 1 \
             WHERE team = $1 RETURNING ",
            edge_columns!()
        ))
        .bind(team.as_str())
        .bind(holder.map(ServerId::as_str))
        .bind(standby.map(ServerId::as_str))
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(EdgeWritten::Done(edge(row)?.into()))
    }

    async fn end_edge(
        &self,
        team: &TeamId,
        at: u64,
        when: Timestamp,
    ) -> Result<EdgeWritten, ServerStoreError> {
        let row: Option<EdgeRow> = sqlx::query_as(concat!(
            "UPDATE edges SET ending = $3, names_left = NULL, revision = revision + 1 \
             WHERE team = $1 AND revision = $2 RETURNING ",
            edge_columns!()
        ))
        .bind(team.as_str())
        .bind(revision(at))
        .bind(millis(when))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map_or(Ok(EdgeWritten::Stale), |row| edge(row).map(|edge| EdgeWritten::Done(edge.into())))
    }

    async fn edge_names_left(&self, edge: &EdgeRecord, when: Timestamp) -> Result<bool, ServerStoreError> {
        let left = sqlx::query(
            "UPDATE edges SET names_left = $4 WHERE team = $1 AND address_id = $2 AND revision = $3 AND \
             (ending IS NOT NULL OR holder IS NULL) AND names_left IS NULL",
        )
        .bind(edge.team.as_str())
        .bind(&edge.address_id)
        .bind(revision(edge.revision))
        .bind(millis(when))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(left.rows_affected() > 0)
    }

    async fn edge_made_in(&self, edge: &EdgeRecord, region: &str) -> Result<bool, ServerStoreError> {
        let kept = sqlx::query(
            "UPDATE edges SET region = $3 WHERE team = $1 AND address_id = $2 AND region IS NULL",
        )
        .bind(edge.team.as_str())
        .bind(&edge.address_id)
        .bind(region)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(kept.rows_affected() > 0)
    }

    async fn edge_routes(
        &self,
        edge: &EdgeRecord,
        routes: &BTreeSet<ServerId>,
        read_at: Option<&ServerId>,
    ) -> Result<bool, ServerStoreError> {
        let written = sqlx::query(
            "UPDATE edges SET routes = $5, read_at = $7 WHERE team = $1 AND address_id = $2 AND revision = $3 AND \
             routes IS NOT DISTINCT FROM $4 AND read_at IS NOT DISTINCT FROM $6",
        )
        .bind(edge.team.as_str())
        .bind(&edge.address_id)
        .bind(revision(edge.revision))
        .bind(kept(&edge.routes))
        .bind(kept(routes))
        .bind(edge.read_at.as_ref().map(ServerId::as_str))
        .bind(read_at.map(ServerId::as_str))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(written.rows_affected() > 0)
    }

    async fn forget_edge(&self, team: &TeamId, at: u64) -> Result<bool, ServerStoreError> {
        let gone = sqlx::query("DELETE FROM edges WHERE team = $1 AND revision = $2")
            .bind(team.as_str())
            .bind(revision(at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }

    async fn ask_address(&self, asked: &EdgeAsked) -> Result<(), ServerStoreError> {
        let made = asked.made.as_ref();
        sqlx::query(
            "INSERT INTO edge_asked (team, label, cloud, asked_at, held_before, address_id, address, told) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (team, label) DO UPDATE SET \
             address_id = EXCLUDED.address_id, address = EXCLUDED.address, told = EXCLUDED.told",
        )
        .bind(asked.team.as_str())
        .bind(&asked.label)
        .bind(asked.cloud.as_str())
        .bind(millis(asked.at))
        .bind(&asked.before)
        .bind(made.map(|(id, _)| id))
        .bind(made.map(|(_, address)| address.to_string()))
        .bind(asked.told)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn addresses_asked(&self) -> Result<Vec<EdgeAsked>, ServerStoreError> {
        let rows: Vec<AskedRow> = sqlx::query_as(
            "SELECT team, label, cloud, asked_at, held_before, address_id, address, told FROM edge_asked \
             ORDER BY team, label",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, asked))
    }

    async fn address_settled(&self, asked: &EdgeAsked) -> Result<(), ServerStoreError> {
        sqlx::query("DELETE FROM edge_asked WHERE team = $1 AND label = $2")
            .bind(asked.team.as_str())
            .bind(&asked.label)
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn lock_edge(&self, team: &TeamId) -> Result<PgLock, ServerStoreError> {
        self.locks.take(&format!("edge:{team}")).await.map_err(unavailable)
    }

    async fn unlock_edge(&self, held: PgLock) {
        held.give_back().await;
    }
}
