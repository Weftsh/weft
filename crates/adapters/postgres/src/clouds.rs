//! `CloudStore` on Postgres: each team's accounts, one per provider, and the servers created in them.

use sqlx::{Postgres, Transaction};
use weft_domain::{
    CloudAccount, CloudKind, CloudServer, MachineId, MonthlyPrice, ScalingMode, ServerCap, ServerId, TeamId,
};
use weft_ports::{CloudStore, CloudStoreError, Disconnected, LimitSet, Reserved};

use crate::server_cap::one_more;
use crate::{PgStores, corrupt, millis, readable, timestamp};

#[path = "clouds_of_teams.rs"]
mod of_teams;

pub(crate) fn unavailable(error: impl std::fmt::Display) -> CloudStoreError {
    CloudStoreError::Unavailable(error.to_string())
}

fn kind(text: &str, table: &str) -> Result<CloudKind, CloudStoreError> {
    CloudKind::parse(text).map_err(|e| unavailable(corrupt(table, &e)))
}

fn team(text: &str, table: &str) -> Result<TeamId, CloudStoreError> {
    TeamId::parse(text).map_err(|e| unavailable(corrupt(table, &e)))
}

/// The column is empty while the provider has not said which machine it is. Anything else that is no id is an error: read
/// as none, its row would pass for a reservation, and a machine that runs would be let go of.
fn machine_id(text: &str) -> Result<Option<MachineId>, CloudStoreError> {
    if text.is_empty() {
        return Ok(None);
    }
    MachineId::parse(text).map(Some).map_err(|e| unavailable(corrupt("cloud_servers", &e)))
}

/// The columns an account is read from, in `AccountRow`'s order.
macro_rules! account_columns {
    () => {
        "team, provider, region, max_servers, sealed_token, created_at, scaling, price_cents, price_currency, size"
    };
}

pub(crate) type AccountRow =
    (String, String, String, i32, Vec<u8>, i64, String, Option<i64>, Option<String>, Option<String>);

pub(crate) fn account(
    (owner, provider, region, max_servers, sealed_token, created_at, scaling, cents, currency, size): AccountRow,
) -> Result<CloudAccount, CloudStoreError> {
    Ok(CloudAccount {
        team: team(&owner, "team_cloud_accounts")?,
        kind: kind(&provider, "team_cloud_accounts")?,
        region,
        max_servers: u32::try_from(max_servers).unwrap_or(0),
        scaling: ScalingMode::parse(&scaling)
            .ok_or_else(|| unavailable(corrupt("team_cloud_accounts", format!("scaling {scaling}"))))?,
        sealed_token,
        created_at: timestamp(created_at),
        price: price(cents, currency),
        size,
    })
}

/// The columns a server made in a cloud is read from, in `ServerRow`'s order.
macro_rules! cloud_server_columns {
    () => {
        "id, team, provider, machine, region, created_at, size, price_cents, price_currency"
    };
}
pub(crate) use cloud_server_columns;

pub(crate) type ServerRow =
    (String, String, String, String, String, i64, Option<String>, Option<i64>, Option<String>);

pub(crate) fn server(
    (id, owner, provider, machine, region, created_at, size, cents, currency): ServerRow,
) -> Result<CloudServer, CloudStoreError> {
    Ok(CloudServer {
        id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("cloud_servers", &e)))?,
        team: team(&owner, "cloud_servers")?,
        kind: kind(&provider, "cloud_servers")?,
        machine: machine_id(&machine)?,
        region,
        created_at: timestamp(created_at),
        size,
        price: price(cents, currency),
    })
}

/// Held for the length of each transaction that weighs servers against a limit (a reservation, a limit set, or an
/// account connected or disconnected), so none counts room another is taking or giving back (a count and a write are not
/// atomic on their own; `specs/tla/CloudLimit.tla`).
const RESERVATIONS: i64 = 0x7765_6674_706f_6f6c;

/// Begins a transaction holding the reservations lock.
async fn locked(stores: &PgStores) -> Result<Transaction<'static, Postgres>, CloudStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(RESERVATIONS)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    Ok(tx)
}

/// The servers `team` keeps with `kind`, reserved or made.
async fn kept(
    tx: &mut Transaction<'static, Postgres>,
    team: &TeamId,
    kind: CloudKind,
) -> Result<u32, CloudStoreError> {
    let (count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM cloud_servers WHERE team = $1 AND provider = $2")
            .bind(team.as_str())
            .bind(kind.as_str())
            .fetch_one(&mut **tx)
            .await
            .map_err(unavailable)?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

fn price_columns(price: Option<&MonthlyPrice>) -> (Option<i64>, Option<&str>) {
    price.map_or((None, None), |p| (i64::try_from(p.cents).ok(), Some(p.currency.as_str())))
}

fn price(cents: Option<i64>, currency: Option<String>) -> Option<MonthlyPrice> {
    Some(MonthlyPrice { cents: u64::try_from(cents?).ok()?, currency: currency? })
}

fn limit(max: u32) -> i32 {
    i32::try_from(max).unwrap_or(i32::MAX)
}

impl CloudStore for PgStores {
    async fn connect(&self, account: CloudAccount) -> Result<LimitSet, CloudStoreError> {
        let mut tx = locked(self).await?;
        let running = kept(&mut tx, &account.team, account.kind).await?;
        if running > account.max_servers {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(LimitSet::BelowServers(running));
        }
        let (cents, currency) = price_columns(account.price.as_ref());
        sqlx::query(
            "INSERT INTO team_cloud_accounts (team, provider, region, max_servers, sealed_token, created_at, \
             scaling, price_cents, price_currency, size) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT \
             (team, provider) DO UPDATE SET region = $3, max_servers = $4, sealed_token = $5, created_at = $6, \
             scaling = $7, price_cents = $8, price_currency = $9, size = $10",
        )
        .bind(account.team.as_str())
        .bind(account.kind.as_str())
        .bind(&account.region)
        .bind(limit(account.max_servers))
        .bind(&account.sealed_token)
        .bind(millis(account.created_at))
        .bind(account.scaling.as_str())
        .bind(cents)
        .bind(currency)
        .bind(account.size.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(LimitSet::Set)
    }

    async fn accounts(&self, team_id: &TeamId) -> Result<Vec<CloudAccount>, CloudStoreError> {
        let rows: Vec<AccountRow> = sqlx::query_as(concat!(
            "SELECT ",
            account_columns!(),
            " FROM team_cloud_accounts WHERE team = $1 ORDER BY provider"
        ))
        .bind(team_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, account))
    }

    async fn accounts_of(&self, teams: &[TeamId]) -> Result<Vec<CloudAccount>, CloudStoreError> {
        let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
        let rows: Vec<AccountRow> = sqlx::query_as(concat!(
            "SELECT ",
            account_columns!(),
            " FROM team_cloud_accounts WHERE team = ANY($1) ORDER BY team COLLATE \"C\", provider"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, account))
    }

    async fn teams(&self) -> Result<Vec<TeamId>, CloudStoreError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT team FROM team_cloud_accounts ORDER BY team")
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(readable(rows, |(owner,)| team(&owner, "team_cloud_accounts")))
    }

    async fn disconnect(&self, team_id: &TeamId, kind: CloudKind) -> Result<Disconnected, CloudStoreError> {
        let mut tx = locked(self).await?;
        if kept(&mut tx, team_id, kind).await? > 0 {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Disconnected::HasServers);
        }
        let gone = sqlx::query("DELETE FROM team_cloud_accounts WHERE team = $1 AND provider = $2")
            .bind(team_id.as_str())
            .bind(kind.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(if gone.rows_affected() > 0 { Disconnected::Done } else { Disconnected::NoAccount })
    }

    async fn reserve(
        &self,
        server: CloudServer,
        cap: Option<ServerCap>,
    ) -> Result<Reserved, CloudStoreError> {
        let mut tx = locked(self).await?;
        let max: Option<(i32,)> =
            sqlx::query_as("SELECT max_servers FROM team_cloud_accounts WHERE team = $1 AND provider = $2")
                .bind(server.team.as_str())
                .bind(server.kind.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(unavailable)?;
        let Some((max,)) = max else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Reserved::AtLimit);
        };
        if i64::from(kept(&mut tx, &server.team, server.kind).await?) >= i64::from(max) {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Reserved::AtLimit);
        }
        if let Err(why) = one_more(&mut tx, &server.team, cap).await.map_err(unavailable)? {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(Reserved::NeedsPlan(why));
        }
        let (cents, currency) = price_columns(server.price.as_ref());
        sqlx::query(
            "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at, size, price_cents, \
             price_currency) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(server.id.as_str())
        .bind(server.team.as_str())
        .bind(server.kind.as_str())
        .bind(server.machine.as_ref().map_or("", MachineId::as_str))
        .bind(&server.region)
        .bind(millis(server.created_at))
        .bind(server.size.as_deref())
        .bind(cents)
        .bind(currency)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Reserved::Kept)
    }

    async fn set_limit(
        &self,
        read: &CloudAccount,
        max: u32,
        price: Option<MonthlyPrice>,
    ) -> Result<LimitSet, CloudStoreError> {
        let mut tx = locked(self).await?;
        let running = kept(&mut tx, &read.team, read.kind).await?;
        let (cents, currency) = price_columns(price.as_ref());
        let changed = sqlx::query(
            "UPDATE team_cloud_accounts SET max_servers = $3, \
             price_cents = CASE WHEN region = $7 AND size IS NOT DISTINCT FROM $8 THEN $4 ELSE price_cents END, \
             price_currency = CASE WHEN region = $7 AND size IS NOT DISTINCT FROM $8 THEN $5 ELSE price_currency END \
             WHERE team = $1 AND provider = $2 AND $6 <= $3",
        )
        .bind(read.team.as_str())
        .bind(read.kind.as_str())
        .bind(limit(max))
        .bind(cents)
        .bind(currency)
        .bind(limit(running))
        .bind(&read.region)
        .bind(read.size.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        let answer = if changed.rows_affected() > 0 {
            LimitSet::Set
        } else {
            let exists: Option<(i32,)> =
                sqlx::query_as("SELECT 1 FROM team_cloud_accounts WHERE team = $1 AND provider = $2")
                    .bind(read.team.as_str())
                    .bind(read.kind.as_str())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(unavailable)?;
            if exists.is_some() { LimitSet::BelowServers(running) } else { LimitSet::NoAccount }
        };
        tx.commit().await.map_err(unavailable)?;
        Ok(answer)
    }

    async fn set_scaling(
        &self,
        team_id: &TeamId,
        kind: CloudKind,
        mode: ScalingMode,
    ) -> Result<bool, CloudStoreError> {
        let changed =
            sqlx::query("UPDATE team_cloud_accounts SET scaling = $3 WHERE team = $1 AND provider = $2")
                .bind(team_id.as_str())
                .bind(kind.as_str())
                .bind(mode.as_str())
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(changed.rows_affected() > 0)
    }

    /// Fills in the provider's id only of a server its own team reserved.
    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        let (cents, currency) = price_columns(server.price.as_ref());
        sqlx::query(
            "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at, size, price_cents, \
             price_currency) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (id) DO UPDATE SET machine = EXCLUDED.machine WHERE cloud_servers.team = EXCLUDED.team",
        )
        .bind(server.id.as_str())
        .bind(server.team.as_str())
        .bind(server.kind.as_str())
        .bind(server.machine.as_ref().map_or("", MachineId::as_str))
        .bind(&server.region)
        .bind(millis(server.created_at))
        .bind(server.size.as_deref())
        .bind(cents)
        .bind(currency)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn set_size(
        &self,
        read: &CloudAccount,
        size: Option<String>,
        price: Option<MonthlyPrice>,
    ) -> Result<bool, CloudStoreError> {
        let (cents, currency) = price_columns(price.as_ref());
        let changed = sqlx::query(
            "UPDATE team_cloud_accounts SET size = $3, price_cents = $4, price_currency = $5 \
             WHERE team = $1 AND provider = $2 AND region = $6",
        )
        .bind(read.team.as_str())
        .bind(read.kind.as_str())
        .bind(size.as_deref())
        .bind(cents)
        .bind(currency)
        .bind(&read.region)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(changed.rows_affected() > 0)
    }

    async fn servers(&self, team_id: &TeamId) -> Result<Vec<CloudServer>, CloudStoreError> {
        let rows: Vec<ServerRow> = sqlx::query_as(concat!(
            "SELECT ",
            cloud_server_columns!(),
            " FROM cloud_servers WHERE team = $1 ORDER BY id"
        ))
        .bind(team_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, server))
    }

    async fn servers_of(&self, teams: &[TeamId]) -> Result<Vec<CloudServer>, CloudStoreError> {
        of_teams::servers_of(self, teams).await
    }

    async fn forget(&self, team_id: &TeamId, server: &ServerId) -> Result<bool, CloudStoreError> {
        let gone = sqlx::query("DELETE FROM cloud_servers WHERE id = $1 AND team = $2")
            .bind(server.as_str())
            .bind(team_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }
}
