//! Services backed up by themselves on Postgres (decision 0214; `specs/tla/ServiceOps.tla`): what is due, and the turn a
//! control plane takes with one, in the transaction it is given.

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{BackupRecord, MarketplaceName, next_due};
use weft_domain::{BackupId, CronSchedule, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{MarketplaceStoreError, ScheduledBackups};

use crate::PgStores;
use crate::marketplace::{bad, ended, from_millis, millis, unavailable};
use crate::marketplace_backups::{add_backup, backup_config};
use crate::marketplace_work::{settled, write_standing};

/// Each half through an index that holds only what has a schedule, or work in hand.
macro_rules! due_services {
    () => {
        "SELECT s.team, s.name FROM marketplace_backup_config c JOIN marketplace_services s ON s.id = c.service \
         WHERE c.schedule IS NOT NULL AND (c.due_at IS NULL OR c.due_at <= $1) \
         UNION SELECT team, name FROM marketplace_services WHERE work_until <= $1"
    };
}

/// When a schedule given at `from` is first due.
pub(super) fn first_due(
    schedule: Option<&CronSchedule>,
    from: Timestamp,
) -> Result<Option<i64>, MarketplaceStoreError> {
    schedule.map(|schedule| millis(next_due(schedule, from))).transpose()
}

impl ScheduledBackups for PgStores {
    async fn due(&self, now: Timestamp) -> Result<Vec<(TeamId, MarketplaceName)>, MarketplaceStoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(due_services!())
            .bind(millis(now)?)
            .fetch_all(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(crate::readable(rows, |(team, name)| {
            let team = TeamId::parse(&team).map_err(|e| bad(&e))?;
            Ok::<_, MarketplaceStoreError>((team, MarketplaceName::parse(&name).map_err(|e| bad(&e))?))
        }))
    }

    async fn take_turn(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        ids: (ServiceWorkId, BackupId),
        now: Timestamp,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let turn = taken(&mut tx, team, name, ids, now).await;
        ended(tx, turn).await.map(Option::flatten)
    }
}

/// `None` when the team has no such service; within, the backup that was begun.
async fn taken(
    tx: &mut Transaction<'_, Postgres>,
    team: &TeamId,
    name: &MarketplaceName,
    ids: (ServiceWorkId, BackupId),
    now: Timestamp,
) -> Result<Option<Option<BackupRecord>>, MarketplaceStoreError> {
    let Some(mut service) = settled(tx, team, name, now).await? else { return Ok(None) };
    let kept: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT due_at FROM marketplace_backup_config WHERE service = $1 AND team = $2 FOR UPDATE",
    )
    .bind(service.id.as_str())
    .bind(team.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let due = kept.and_then(|(due,)| due).map(from_millis).transpose()?;
    let config = backup_config(&mut **tx, team, &service.id).await?;
    let turn = config.and_then(|config| service.take_turn(&config, due, ids, now));
    if let Some((next, _)) = &turn {
        sqlx::query("UPDATE marketplace_backup_config SET due_at = $3 WHERE service = $1 AND team = $2")
            .bind(service.id.as_str())
            .bind(team.as_str())
            .bind(millis(*next)?)
            .execute(&mut **tx)
            .await
            .map_err(unavailable)?;
    }
    let begun = turn.and_then(|(_, begun)| begun);
    if let Some(record) = &begun {
        add_backup(tx, record).await?;
    }
    write_standing(tx, &service).await?;
    Ok(Some(begun))
}
