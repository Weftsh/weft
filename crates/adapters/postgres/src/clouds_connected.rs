//! A cloud account kept, in one step with the look at the servers its team keeps there.

use weft_domain::{CloudAccount, ServerId};
use weft_ports::{CloudStoreError, LimitSet};

use super::{kept, limit, locked, price_columns, unavailable};
use crate::{PgStores, millis};

/// Keeps `account`, where it was `checked` against each server its team keeps there, or against none on purpose.
pub(super) async fn connect(
    stores: &PgStores,
    account: CloudAccount,
    checked: Option<&[ServerId]>,
) -> Result<LimitSet, CloudStoreError> {
    let mut tx = locked(stores).await?;
    if let Some(checked) = checked {
        let checked: Vec<&str> = checked.iter().map(ServerId::as_str).collect();
        let (since,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM cloud_servers WHERE team = $1 AND provider = $2 AND id <> ALL($3))",
        )
        .bind(account.team.as_str())
        .bind(account.kind.as_str())
        .bind(&checked)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        if since {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(LimitSet::ServerSince);
        }
    }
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
