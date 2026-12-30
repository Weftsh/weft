//! How a server stands, and who drains it, on Postgres (`specs/tla/Autoscaler.tla`, `specs/tla/WhoDrains.tla`): changed in
//! a transaction that holds the pool's lock (`crate::pool`), as a move's booking does, so none is booked in between.

use weft_domain::{MoveCause, ServerId, Standing};
use weft_ports::ServerStoreError;

use crate::pool::{locked, standing_of};
use crate::servers::unavailable;
use crate::{PgStores, corrupt};

pub(crate) async fn stand(
    stores: &PgStores,
    server: &ServerId,
    from: Standing,
    to: Standing,
    autoscaler: bool,
) -> Result<bool, ServerStoreError> {
    let mut tx = locked(stores).await?;
    let stands = stood(&mut tx, server, from, to, autoscaler).await?;
    tx.commit().await.map_err(unavailable)?;
    Ok(stands)
}

/// `ServerStore::stand` in `tx`, which holds the pool's lock: whether `server` now stands as `to`.
pub(crate) async fn stood(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    server: &ServerId,
    from: Standing,
    to: Standing,
    autoscaler: bool,
) -> Result<bool, ServerStoreError> {
    let allowed = standing_of(tx, server).await? == Some(from)
        && (!autoscaler || autoscaler_may(tx, server, to).await?);
    if allowed {
        let by = if autoscaler { MoveCause::Autoscaler } else { MoveCause::Drain };
        sqlx::query("UPDATE servers SET standing = $2, drained_by = $3 WHERE id = $1")
            .bind(server.as_str())
            .bind(to.as_str())
            .bind((to == Standing::Draining).then_some(by.as_str()))
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
        if from == Standing::Active && to == Standing::Draining {
            crate::spreads::drain(tx, server).await?;
        }
    }
    Ok(allowed)
}

/// Whether the autoscaler may have `server` stand as `to`: drain it only beside another active server of its team and
/// while no app leaves it for memory and no marketplace service is on it, and end no drain of a person's.
async fn autoscaler_may(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    server: &ServerId,
    to: Standing,
) -> Result<bool, ServerStoreError> {
    let asked = if to == Standing::Draining {
        concat!(
            "SELECT EXISTS (SELECT 1 FROM servers WHERE standing = 'active' AND id <> $1 \
                 AND team = (SELECT team FROM servers WHERE id = $1)) \
             AND NOT EXISTS (SELECT 1 FROM moves WHERE from_server = $1 AND cause = $2 AND ",
            crate::moves::under_way!(),
            ") AND NOT EXISTS (SELECT 1 FROM marketplace_services WHERE server = $1)"
        )
    } else {
        "SELECT NOT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND drained_by = $2)"
    };
    let cause = if to == Standing::Draining { MoveCause::Memory } else { MoveCause::Drain };
    let (may,): (bool,) = sqlx::query_as(asked)
        .bind(server.as_str())
        .bind(cause.as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(may)
}

pub(crate) async fn drained_by(
    stores: &PgStores,
    server: &ServerId,
) -> Result<Option<MoveCause>, ServerStoreError> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT drained_by FROM servers WHERE id = $1 AND standing = 'draining'")
            .bind(server.as_str())
            .fetch_optional(&stores.pool)
            .await
            .map_err(unavailable)?;
    row.and_then(|(by,)| by)
        .map(|by| {
            MoveCause::parse(&by).ok_or_else(|| unavailable(corrupt("servers", format!("drained_by {by}"))))
        })
        .transpose()
}

#[cfg(test)]
#[path = "stand_tests.rs"]
mod tests;
