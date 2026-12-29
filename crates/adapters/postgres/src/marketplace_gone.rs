//! `GoneServices` on Postgres (decision 2051; `specs/tla/ServiceRuns.tla`): what each server still has to remove of the
//! services that were deleted. `crate::pool::retire` forgets what a server had to remove as it retires it.

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{ServerId, ServiceId, TeamId};
use weft_ports::{GoneServices, MarketplaceStoreError};

use crate::marketplace::{bad, unavailable};
use crate::{PgStores, readable};

/// Remembers `service` for its server, in the transaction that deletes it. The server's row is held against its retirement,
/// which comes before all of this, and then nothing is remembered, or after it, and then forgets this too.
pub(super) async fn remember(
    tx: &mut Transaction<'_, Postgres>,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    let Some(server) = &service.server else { return Ok(()) };
    sqlx::query(
        "INSERT INTO marketplace_gone (service, team, server) \
         SELECT $1, team, id FROM servers WHERE id = $2 AND team = $3 AND standing <> 'retired' FOR SHARE",
    )
    .bind(service.id.as_str())
    .bind(server.as_str())
    .bind(service.team.as_str())
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl GoneServices for PgStores {
    async fn to_remove(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Vec<ServiceId>, MarketplaceStoreError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT service FROM marketplace_gone WHERE server = $1 AND team = $2 ORDER BY service",
        )
        .bind(server.as_str())
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, |(id,)| ServiceId::parse(&id).map_err(|e| bad(&e))))
    }

    async fn removed(
        &self,
        team: &TeamId,
        server: &ServerId,
        service: &ServiceId,
    ) -> Result<bool, MarketplaceStoreError> {
        let forgotten =
            sqlx::query("DELETE FROM marketplace_gone WHERE service = $1 AND server = $2 AND team = $3")
                .bind(service.as_str())
                .bind(server.as_str())
                .bind(team.as_str())
                .execute(&self.pool)
                .await
                .map_err(unavailable)?;
        Ok(forgotten.rows_affected() > 0)
    }
}
