//! Backup config and records for `MarketplaceStore` on Postgres (decision 0214).

use weft_domain::marketplace::{BackupRecord, BackupStatus, MAX_BACKUPS_KEPT, MarketplaceBackupConfig};
use weft_domain::{BackupId, ServiceId, TeamId, Timestamp};
use weft_ports::MarketplaceStoreError;

use super::PgStores;
use super::marketplace::{BackupConfigRow, BackupRow, millis, read_backup, read_backup_config, unavailable};

pub(super) async fn set_backup_config(
    stores: &PgStores,
    config: MarketplaceBackupConfig,
) -> Result<(), MarketplaceStoreError> {
    let place = &config.place;
    sqlx::query(
        "INSERT INTO marketplace_backup_config \
         (service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) \
         ON CONFLICT (service) DO UPDATE SET team=$2, endpoint=$3, region=$4, bucket=$5, prefix=$6, \
         access_key=$7, sealed_secret=$8, schedule=$9, connected_at=$10",
    )
    .bind(config.service.as_str())
    .bind(config.team.as_str())
    .bind(&place.endpoint)
    .bind(&place.region)
    .bind(&place.bucket)
    .bind(&place.prefix)
    .bind(&config.access_key)
    .bind(&config.sealed_secret)
    .bind(&config.schedule)
    .bind(millis(config.connected_at)?)
    .execute(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}

pub(super) async fn backup_config(
    stores: &PgStores,
    service: &ServiceId,
) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
    let row: Option<BackupConfigRow> = sqlx::query_as(
        "SELECT service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at \
         FROM marketplace_backup_config WHERE service = $1",
    )
    .bind(service.as_str())
    .fetch_optional(&stores.pool)
    .await
    .map_err(unavailable)?;
    row.map(read_backup_config).transpose()
}

pub(super) async fn clear_backup_config(
    stores: &PgStores,
    service: &ServiceId,
) -> Result<bool, MarketplaceStoreError> {
    let done = sqlx::query("DELETE FROM marketplace_backup_config WHERE service = $1")
        .bind(service.as_str())
        .execute(&stores.pool)
        .await
        .map_err(unavailable)?;
    Ok(done.rows_affected() > 0)
}

pub(super) async fn add_backup(stores: &PgStores, backup: BackupRecord) -> Result<(), MarketplaceStoreError> {
    sqlx::query(
        "INSERT INTO marketplace_backups \
         (id, service, team, object_key, status, bytes, created_at, finished_at, detail) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(backup.id.as_str())
    .bind(backup.service.as_str())
    .bind(backup.team.as_str())
    .bind(&backup.object_key)
    .bind(backup.status.as_str())
    .bind(backup.bytes.map(|b| i64::try_from(b).unwrap_or(i64::MAX)))
    .bind(millis(backup.created_at)?)
    .bind(backup.finished_at.map(millis).transpose()?)
    .bind(&backup.detail)
    .execute(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}

pub(super) async fn backups(
    stores: &PgStores,
    service: &ServiceId,
) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
    let rows: Vec<BackupRow> = sqlx::query_as(
        "SELECT id, service, team, object_key, status, bytes, created_at, finished_at, detail \
         FROM marketplace_backups WHERE service = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(service.as_str())
    .bind(MAX_BACKUPS_KEPT as i64)
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    rows.into_iter().map(read_backup).collect()
}

pub(super) async fn update_backup(
    stores: &PgStores,
    id: &BackupId,
    status: BackupStatus,
    bytes: Option<u64>,
    finished_at: Option<Timestamp>,
    detail: Option<String>,
) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
    let done = sqlx::query(
        "UPDATE marketplace_backups SET status=$2, bytes=$3, finished_at=$4, detail=$5 WHERE id=$1",
    )
    .bind(id.as_str())
    .bind(status.as_str())
    .bind(bytes.map(|b| i64::try_from(b).unwrap_or(i64::MAX)))
    .bind(finished_at.map(millis).transpose()?)
    .bind(&detail)
    .execute(&stores.pool)
    .await
    .map_err(unavailable)?;
    if done.rows_affected() == 0 {
        return Ok(None);
    }
    let row: BackupRow = sqlx::query_as(
        "SELECT id, service, team, object_key, status, bytes, created_at, finished_at, detail \
         FROM marketplace_backups WHERE id = $1",
    )
    .bind(id.as_str())
    .fetch_one(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(Some(read_backup(row)?))
}

pub(super) async fn find_backup(
    stores: &PgStores,
    team: &TeamId,
    id: &BackupId,
) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
    let row: Option<BackupRow> = sqlx::query_as(
        "SELECT id, service, team, object_key, status, bytes, created_at, finished_at, detail \
         FROM marketplace_backups WHERE team = $1 AND id = $2",
    )
    .bind(team.as_str())
    .bind(id.as_str())
    .fetch_optional(&stores.pool)
    .await
    .map_err(unavailable)?;
    row.map(read_backup).transpose()
}
