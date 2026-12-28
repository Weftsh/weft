//! A server made in a cloud account kept or forgotten on Postgres, with the word that tells of it or without, in one
//! transaction (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves neither the change
//! nor the word. Each step is one conditional write, which its row's own lock judges.

use sqlx::{PgExecutor, Postgres, Transaction};
use weft_domain::{CloudServer, MachineId, ServerId, TeamId};
use weft_ports::{CloudStoreError, TellsOfClouds, Word};

use crate::clouds::{price_columns, unavailable};
use crate::{PgStores, millis};

/// `CloudStore::forget`, by `on`.
pub(crate) async fn forgotten<'c>(
    on: impl PgExecutor<'c>,
    team: &TeamId,
    server: &ServerId,
) -> Result<bool, CloudStoreError> {
    let gone = sqlx::query("DELETE FROM cloud_servers WHERE id = $1 AND team = $2")
        .bind(server.as_str())
        .bind(team.as_str())
        .execute(on)
        .await
        .map_err(unavailable)?;
    Ok(gone.rows_affected() > 0)
}

/// `CloudStore::created`, by `on`, and whether it kept `server`: it fills in the provider's id only of a server its own
/// team reserved, and with `once` only where there is none yet.
pub(crate) async fn made<'c>(
    on: impl PgExecutor<'c>,
    server: &CloudServer,
    once: bool,
) -> Result<bool, CloudStoreError> {
    let (cents, currency) = price_columns(server.price.as_ref());
    let kept = sqlx::query(
        "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at, size, price_cents, \
         price_currency) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (id) DO UPDATE SET machine = EXCLUDED.machine WHERE cloud_servers.team = EXCLUDED.team \
         AND (NOT $10 OR cloud_servers.machine = '')",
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
    .bind(once)
    .execute(on)
    .await
    .map_err(unavailable)?;
    Ok(kept.rows_affected() > 0)
}

/// Keeps what `tx` holds with `word`, or neither: nothing where the step changed nothing.
async fn told(
    mut tx: Transaction<'static, Postgres>,
    changed: Result<bool, CloudStoreError>,
    word: &Word,
) -> Result<bool, CloudStoreError> {
    let changed = match changed {
        Ok(true) => crate::tells::say(&mut tx, word).await.map(|()| true).map_err(unavailable),
        not => not,
    };
    match changed {
        Ok(true) => tx.commit().await.map(|()| true).map_err(unavailable),
        // Asked for, not left to the drop: the server's row is locked until it is done.
        not => {
            let undone = tx.rollback().await.map_err(unavailable);
            not.and_then(|unchanged| undone.map(|()| unchanged))
        }
    }
}

impl TellsOfClouds<PgStores> for PgStores {
    async fn forget_telling(
        &self,
        _: &PgStores,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let gone = forgotten(&mut *tx, team, server).await;
        told(tx, gone, word).await
    }

    async fn created_telling(
        &self,
        _: &PgStores,
        server: CloudServer,
        word: &Word,
    ) -> Result<bool, CloudStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let kept = made(&mut *tx, &server, true).await;
        told(tx, kept, word).await
    }
}
