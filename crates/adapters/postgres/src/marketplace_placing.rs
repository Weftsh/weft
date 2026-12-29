//! A new marketplace service given its server (decision 0214): it holds memory there, as an app does, so it is written under
//! the pool's lock (`crate::pool`), which whatever else takes room holds (`specs/tla/Placement.tla`, `specs/tla/Moves.tla`).

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{ServerId, Standing};
use weft_ports::MarketplaceStoreError;

use crate::PgStores;
use crate::marketplace::{bad, unavailable};
use crate::room::has_room;

type Tx = Transaction<'static, Postgres>;

/// The transaction `service` is written in: it holds the pool's lock where the service is given a server. Taken before the
/// team's own lock, which nobody holds while waiting for the pool's.
pub(super) async fn begun(
    stores: &PgStores,
    service: &MarketplaceService,
) -> Result<Tx, MarketplaceStoreError> {
    match service.server {
        Some(_) => crate::pool::locked(stores).await.map_err(unavailable),
        None => stores.pool.begin().await.map_err(unavailable),
    }
}

/// Whether `server` takes `service`, or why not, read under the pool's lock. Another team's is as one there is not.
pub(super) async fn takes(
    tx: &mut Tx,
    server: &ServerId,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT standing, runs_services FROM servers WHERE id = $1 AND team = $2")
            .bind(server.as_str())
            .bind(service.team.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    let Some((standing, runs_services)) = row else { return Err(MarketplaceStoreError::NoServer) };
    let standing = Standing::parse(&standing).ok_or_else(|| bad(&format!("standing {standing}")))?;
    if standing != Standing::Active {
        return Err(MarketplaceStoreError::ServerStands(standing));
    }
    if !runs_services {
        return Err(MarketplaceStoreError::RunsNoServices);
    }
    match service.memory_mb {
        Some(mb) if !has_room(tx, server, mb).await.map_err(unavailable)? => {
            Err(MarketplaceStoreError::NoRoom)
        }
        _ => Ok(()),
    }
}
