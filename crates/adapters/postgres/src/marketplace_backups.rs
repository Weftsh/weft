//! Backup config and records for `MarketplaceStore` on Postgres (decision 0214).

use std::collections::BTreeMap;

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{
    BackupKey, BackupRecord, BackupState, BackupsTo, Dump, MAX_BACKUPS_KEPT, MAX_BACKUPS_OF_DELETED,
    MAX_FAILURES_KEPT, MarketplaceBackupConfig, MarketplaceName, RecordEnd, Sha256Hex, TemplateId, to_forget,
};
use weft_domain::{BackupId, BucketPlace, CronSchedule, ServiceId, TeamId, Timestamp};
use weft_ports::MarketplaceStoreError;

use super::PgStores;
use super::marketplace::{bad, from_millis, from_row, millis, unavailable};
use super::marketplace_schedule::first_due;

type BackupConfigRow = (String, String, String, String, String, String, String, Vec<u8>, Option<String>, i64);

struct BackupRow {
    id: String,
    service: String,
    service_name: String,
    template: String,
    team: String,
    endpoint: String,
    region: String,
    bucket: String,
    prefix: String,
    object_key: String,
    status: String,
    bytes: Option<i64>,
    sha256: Option<String>,
    created_at: i64,
    finished_at: Option<i64>,
    detail: Option<String>,
    scheduled: bool,
}

from_row!(BackupRow: id, service, service_name, template, team, endpoint, region, bucket, prefix, object_key, status,
    bytes, sha256, created_at, finished_at, detail, scheduled);

macro_rules! columns {
    () => {
        "id, service, service_name, template, team, endpoint, region, bucket, prefix, object_key, status, bytes, \
         sha256, created_at, finished_at, detail, scheduled"
    };
}

fn read_backup_config(row: BackupConfigRow) -> Result<MarketplaceBackupConfig, MarketplaceStoreError> {
    let (service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at) =
        row;
    Ok(MarketplaceBackupConfig {
        service: ServiceId::parse(&service).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        place: BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix)).map_err(|e| bad(&e))?,
        // What `own_bucket` is computed from.
        key: if access_key.is_empty() {
            BackupKey::Teams { sealed_nothing: sealed_secret }
        } else {
            BackupKey::Own { access_key, sealed_secret }
        },
        schedule: schedule.as_deref().map(CronSchedule::parse).transpose().map_err(|e| bad(&e))?,
        connected_at: from_millis(connected_at)?,
    })
}

fn read_backup(row: BackupRow) -> Result<BackupRecord, MarketplaceStoreError> {
    let at = row.finished_at.map(from_millis).transpose()?;
    let bytes = row.bytes.and_then(|bytes| u64::try_from(bytes).ok());
    let sha256 = row.sha256.as_deref().and_then(Sha256Hex::parse);
    let state = match (row.status.as_str(), at, bytes, sha256) {
        ("pending", ..) => BackupState::Pending,
        ("complete", Some(at), Some(bytes), Some(sha256)) => {
            BackupState::Complete { dump: Dump { bytes, sha256 }, at }
        }
        ("failed", Some(at), ..) => BackupState::Failed { why: row.detail.unwrap_or_default(), at },
        (status, ..) => return Err(bad(&format!("{status} backup {}, part of it missing", row.id))),
    };
    Ok(BackupRecord {
        id: BackupId::parse(&row.id).map_err(|e| bad(&e))?,
        service: ServiceId::parse(&row.service).map_err(|e| bad(&e))?,
        service_name: MarketplaceName::parse(&row.service_name).map_err(|e| bad(&e))?,
        template: TemplateId::parse(&row.template).map_err(|e| bad(&e))?,
        team: TeamId::parse(&row.team).map_err(|e| bad(&e))?,
        place: BucketPlace::parse(&row.endpoint, &row.region, &row.bucket, Some(&row.prefix))
            .map_err(|e| bad(&e))?,
        object_key: row.object_key,
        state,
        created_at: from_millis(row.created_at)?,
        scheduled: row.scheduled,
    })
}

pub(super) async fn set_backup_config(
    stores: &PgStores,
    config: MarketplaceBackupConfig,
) -> Result<(), MarketplaceStoreError> {
    let place = &config.place;
    let (access_key, sealed_secret): (&str, &[u8]) = match &config.key {
        BackupKey::Own { access_key, sealed_secret } => (access_key, sealed_secret),
        BackupKey::Teams { sealed_nothing } => ("", sealed_nothing),
    };
    // A schedule that is given again as it was keeps its turn, so that nothing due is lost with a new key.
    sqlx::query(
        "INSERT INTO marketplace_backup_config \
         (service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at, \
         due_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
         ON CONFLICT (service) DO UPDATE SET endpoint=$3, region=$4, bucket=$5, prefix=$6, \
         access_key=$7, sealed_secret=$8, schedule=$9, connected_at=$10, due_at=CASE \
         WHEN marketplace_backup_config.schedule = $9 THEN marketplace_backup_config.due_at ELSE $11 END \
         WHERE marketplace_backup_config.team = EXCLUDED.team",
    )
    .bind(config.service.as_str())
    .bind(config.team.as_str())
    .bind(&place.endpoint)
    .bind(&place.region)
    .bind(&place.bucket)
    .bind(&place.prefix)
    .bind(access_key)
    .bind(sealed_secret)
    .bind(config.schedule.as_ref().map(ToString::to_string))
    .bind(millis(config.connected_at)?)
    .bind(first_due(config.schedule.as_ref(), config.connected_at)?)
    .execute(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(())
}

pub(super) async fn backup_config(
    executor: impl sqlx::Executor<'_, Database = Postgres>,
    team: &TeamId,
    service: &ServiceId,
) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
    let row: Option<BackupConfigRow> = sqlx::query_as(
        "SELECT service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at \
         FROM marketplace_backup_config WHERE service = $1 AND team = $2",
    )
    .bind(service.as_str())
    .bind(team.as_str())
    .fetch_optional(executor)
    .await
    .map_err(unavailable)?;
    row.map(read_backup_config).transpose()
}

pub(super) async fn clear_backup_config(
    stores: &PgStores,
    team: &TeamId,
    service: &ServiceId,
) -> Result<bool, MarketplaceStoreError> {
    let done = sqlx::query("DELETE FROM marketplace_backup_config WHERE service = $1 AND team = $2")
        .bind(service.as_str())
        .bind(team.as_str())
        .execute(&stores.pool)
        .await
        .map_err(unavailable)?;
    Ok(done.rows_affected() > 0)
}

/// Keeps the record of a backup that begins.
pub(super) async fn add_backup(
    tx: &mut Transaction<'_, Postgres>,
    backup: &BackupRecord,
) -> Result<(), MarketplaceStoreError> {
    let place = &backup.place;
    sqlx::query(
        "INSERT INTO marketplace_backups (id, service, service_name, template, team, endpoint, region, bucket, \
         prefix, object_key, status, created_at, scheduled) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(backup.id.as_str())
    .bind(backup.service.as_str())
    .bind(backup.service_name.as_str())
    .bind(backup.template.as_str())
    .bind(backup.team.as_str())
    .bind(&place.endpoint)
    .bind(&place.region)
    .bind(&place.bucket)
    .bind(&place.prefix)
    .bind(&backup.object_key)
    .bind(backup.state.as_str())
    .bind(millis(backup.created_at)?)
    .bind(backup.scheduled)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// Ends a backup's record, with its word in the team's activity log if it needs one, and forgets those of its service past
/// the newest that are kept. Whether there is such a record, which reads.
pub(super) async fn end_backup(
    tx: &mut Transaction<'_, Postgres>,
    team: &TeamId,
    service: &ServiceId,
    RecordEnd { backup: id, state, last }: &RecordEnd,
) -> Result<bool, MarketplaceStoreError> {
    let (at, dump, why): (Option<Timestamp>, Option<&Dump>, Option<&str>) = match state {
        BackupState::Pending => (None, None, None),
        BackupState::Complete { dump, at } => (Some(*at), Some(dump), None),
        BackupState::Failed { why, at } => (Some(*at), None, Some(why)),
    };
    let bytes = dump.map(|dump| i64::try_from(dump.bytes).map_err(|_| unavailable("the dump is too large")));
    sqlx::query(
        "UPDATE marketplace_backups SET status = $4, finished_at = $5, bytes = $6, sha256 = $7, detail = $8 \
         WHERE id = $1 AND team = $2 AND service = $3",
    )
    .bind(id.as_str())
    .bind(team.as_str())
    .bind(service.as_str())
    .bind(state.as_str())
    .bind(at.map(millis).transpose()?)
    .bind(bytes.transpose()?)
    .bind(dump.map(|dump| dump.sha256.as_str()))
    .bind(why)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    let kept = backups(&mut **tx, team, service).await?;
    let record = kept.iter().find(|record| record.id == *id);
    if let Some(entry) = record.and_then(|record| record.entry(last.is_some())) {
        crate::activity::log(&mut **tx, &entry).await.map_err(unavailable)?;
    }
    forget(tx, team, to_forget(&kept, MAX_BACKUPS_KEPT, MAX_FAILURES_KEPT)).await?;
    Ok(record.is_some())
}

/// Lets go of the records of `service`, which is deleted: those of its dumps stay, for a service made in its place, up to
/// what is kept of all a team deleted.
pub(super) async fn leave_backups(
    tx: &mut Transaction<'_, Postgres>,
    team: &TeamId,
) -> Result<(), MarketplaceStoreError> {
    let left = backups_of_deleted(&mut **tx, team).await?;
    let unfinished = left.iter().filter(|record| record.state == BackupState::Pending);
    let mut gone: Vec<BackupId> = unfinished.map(|record| record.id.clone()).collect();
    gone.extend(to_forget(&left, MAX_BACKUPS_OF_DELETED, 0));
    forget(tx, team, gone).await
}

async fn forget(
    tx: &mut Transaction<'_, Postgres>,
    team: &TeamId,
    gone: Vec<BackupId>,
) -> Result<(), MarketplaceStoreError> {
    if gone.is_empty() {
        return Ok(());
    }
    let gone: Vec<&str> = gone.iter().map(BackupId::as_str).collect();
    sqlx::query("DELETE FROM marketplace_backups WHERE team = $1 AND id = ANY($2)")
        .bind(team.as_str())
        .bind(&gone)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    Ok(())
}

/// A service's own, newest first.
pub(super) async fn backups(
    executor: impl sqlx::Executor<'_, Database = Postgres>,
    team: &TeamId,
    service: &ServiceId,
) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
    let rows: Vec<BackupRow> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM marketplace_backups WHERE team = $1 AND service = $2 ORDER BY created_at DESC, id DESC"
    ))
    .bind(team.as_str())
    .bind(service.as_str())
    .fetch_all(executor)
    .await
    .map_err(unavailable)?;
    Ok(crate::readable(rows, read_backup))
}

/// Those whose service the team has deleted, newest first.
pub(super) async fn backups_of_deleted(
    executor: impl sqlx::Executor<'_, Database = Postgres>,
    team: &TeamId,
) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
    let rows: Vec<BackupRow> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM marketplace_backups b WHERE team = $1 AND NOT EXISTS (SELECT 1 FROM marketplace_services s \
          WHERE s.id = b.service) ORDER BY created_at DESC, id DESC"
    ))
    .bind(team.as_str())
    .fetch_all(executor)
    .await
    .map_err(unavailable)?;
    Ok(crate::readable(rows, read_backup))
}

pub(super) async fn backups_to(
    stores: &PgStores,
    team: &TeamId,
) -> Result<BTreeMap<ServiceId, BackupsTo>, MarketplaceStoreError> {
    let rows: Vec<ConfiguredRow> = sqlx::query_as(concat!(
        "SELECT ",
        configured_columns!(),
        " FROM marketplace_backup_config WHERE team = $1"
    ))
    .bind(team.as_str())
    .fetch_all(&stores.pool)
    .await
    .map_err(unavailable)?;
    Ok(configured(rows))
}

/// What `ConfiguredRow` reads, in its order: nothing of a key.
macro_rules! configured_columns {
    () => {
        "service, own_bucket, schedule, endpoint, region, bucket, prefix"
    };
}
pub(crate) use configured_columns;

pub(super) type ConfiguredRow = (String, bool, Option<String>, String, String, String, String);

/// The services these rows of `marketplace_backup_config` are of, and where their backups go.
pub(super) fn configured(rows: Vec<ConfiguredRow>) -> BTreeMap<ServiceId, BackupsTo> {
    let read = |(id, own_bucket, schedule, endpoint, region, bucket, prefix): ConfiguredRow| {
        let to = BackupsTo {
            place: BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix)).map_err(|e| bad(&e))?,
            own_bucket,
            schedule: schedule.as_deref().map(CronSchedule::parse).transpose().map_err(|e| bad(&e))?,
        };
        Ok::<_, MarketplaceStoreError>((ServiceId::parse(&id).map_err(|e| bad(&e))?, to))
    };
    crate::readable(rows, read).into_iter().collect()
}

pub(super) async fn find_backup(
    stores: &PgStores,
    team: &TeamId,
    id: &BackupId,
) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
    let row: Option<BackupRow> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM marketplace_backups WHERE team = $1 AND id = $2"
    ))
    .bind(team.as_str())
    .bind(id.as_str())
    .fetch_optional(&stores.pool)
    .await
    .map_err(unavailable)?;
    row.map(read_backup).transpose()
}
