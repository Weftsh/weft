//! `MarketplaceStore` on Postgres (decision 0214).

use std::collections::BTreeSet;

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{
    BackupRecord, MAX_SERVICES, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, NewWork, ServiceChange, ServiceStatus, ServiceWork, TemplateId, WorkEnd,
};
use weft_domain::{BackupId, EnvTarget, ProjectId, ServerId, ServiceId, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, MarketplaceStoreError, NewLink, Relinked};

use crate::marketplace_links::{held, linked, links_of};
use crate::marketplace_placing::{begun, takes};
use crate::pool::megabytes;
use crate::{PgStores, corrupt};

/// Reads each field of a row's struct from the column of its name; the row names itself by its `id`.
macro_rules! from_row {
    ($row:ident: $($column:ident),+ $(,)?) => {
        impl crate::rows::Named for $row {
            fn name(&self) -> String {
                self.id.clone()
            }
        }

        impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for $row {
            fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
                Ok(Self { $($column: sqlx::Row::try_get(row, stringify!($column))?),+ })
            }
        }
    };
}
pub(super) use from_row;

pub(super) struct ServiceRow {
    pub(super) id: String,
    pub(super) team: String,
    pub(super) name: String,
    pub(super) template: String,
    pub(super) status: String,
    pub(super) server: Option<String>,
    pub(super) image: Option<String>,
    pub(super) memory_mb: Option<i64>,
    pub(super) port: Option<i32>,
    pub(super) work: Option<String>,
    pub(super) work_backup: Option<String>,
    pub(super) work_until: Option<i64>,
    pub(super) sealed_password: Vec<u8>,
    pub(super) detail: Option<String>,
    pub(super) created_at: i64,
}

from_row!(ServiceRow: id, team, name, template, status, server, image, memory_mb, port, work, work_backup, work_until,
    sealed_password, detail, created_at);

/// What `ServiceRow` reads, for `concat!` to join into a query's literal.
macro_rules! service_columns {
    () => {
        concat!($crate::marketplace_list::listed_columns!(), ", sealed_password")
    };
}
pub(super) use service_columns;

pub(super) fn unavailable(error: impl std::fmt::Display) -> MarketplaceStoreError {
    MarketplaceStoreError::Unavailable(error.to_string())
}

pub(super) fn bad(what: &dyn std::fmt::Display) -> MarketplaceStoreError {
    unavailable(corrupt("marketplace", what))
}

pub(super) fn millis(ts: Timestamp) -> Result<i64, MarketplaceStoreError> {
    i64::try_from(ts.as_millis()).map_err(|_| unavailable("the time is beyond what Postgres keeps"))
}

pub(super) fn from_millis(value: i64) -> Result<Timestamp, MarketplaceStoreError> {
    let ms = u64::try_from(value).map_err(|_| bad(&format!("timestamp {value}")))?;
    Ok(Timestamp::from_millis(ms))
}

pub(super) fn read_service(
    row: ServiceRow,
    links: BTreeSet<MarketplaceLink>,
) -> Result<MarketplaceService, MarketplaceStoreError> {
    let work = match (row.work, row.work_backup, row.work_until) {
        (Some(id), Some(backup), Some(until)) => Some(ServiceWork {
            id: ServiceWorkId::parse(&id).map_err(|e| bad(&e))?,
            backup: BackupId::parse(&backup).map_err(|e| bad(&e))?,
            until: from_millis(until)?,
        }),
        (None, None, None) => None,
        _ => return Err(bad(&format!("work of {}, part of it missing", row.id))),
    };
    let port = |p| u16::try_from(p).map_err(|_| bad(&format!("port {p}")));
    Ok(MarketplaceService {
        id: ServiceId::parse(&row.id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&row.team).map_err(|e| bad(&e))?,
        name: MarketplaceName::parse(&row.name).map_err(|e| bad(&e))?,
        template: TemplateId::parse(&row.template).map_err(|e| bad(&e))?,
        status: ServiceStatus::parse(&row.status).ok_or_else(|| bad(&format!("status {}", row.status)))?,
        server: row.server.map(|s| ServerId::parse(&s)).transpose().map_err(|e| bad(&e))?,
        image: row.image,
        memory_mb: row.memory_mb.map(u64::try_from).transpose().map_err(|e| bad(&e))?,
        port: row.port.map(port).transpose()?,
        work,
        sealed_password: row.sealed_password,
        links,
        created_at: from_millis(row.created_at)?,
        detail: row.detail,
    })
}

/// Ends the transaction: kept where something was done, else rolled back here, not on drop, as a dropped transaction's
/// ROLLBACK waits for a task to send it, holding what it locked (CLAUDE.md, "Known fixes").
pub(super) async fn ended<T>(
    tx: Transaction<'_, Postgres>,
    did: Result<Option<T>, MarketplaceStoreError>,
) -> Result<Option<T>, MarketplaceStoreError> {
    match did {
        Ok(Some(did)) => tx.commit().await.map_err(unavailable).map(|()| Some(did)),
        nothing => tx.rollback().await.map_err(unavailable).and(nothing),
    }
}

/// Writes where a service stands: all of it but its links, its password and who it is.
pub(super) async fn write_standing(
    tx: &mut Transaction<'_, Postgres>,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    let work = service.work.as_ref();
    sqlx::query(
        "UPDATE marketplace_services SET status = $3, server = $4, port = $5, detail = $6, work = $7, \
         work_backup = $8, work_until = $9 WHERE id = $1 AND team = $2",
    )
    .bind(service.id.as_str())
    .bind(service.team.as_str())
    .bind(service.status.as_str())
    .bind(service.server.as_ref().map(ServerId::as_str))
    .bind(service.port.map(i32::from))
    .bind(&service.detail)
    .bind(work.map(|work| work.id.as_str()))
    .bind(work.map(|work| work.backup.as_str()))
    .bind(work.map(|work| millis(work.until)).transpose()?)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// Writes a new service, one at a time for each team, so none counts the others before another is written. The lock's key is
/// hashed by Postgres, as every other is: two releases of the control plane side by side take the same one.
async fn insert(
    tx: &mut Transaction<'static, Postgres>,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('marketplace:' || $1, 0))")
        .bind(service.team.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    let (taken, count): (bool, i64) = sqlx::query_as(
        "SELECT bool_or(name = $2) IS TRUE, count(*) FROM marketplace_services WHERE team = $1",
    )
    .bind(service.team.as_str())
    .bind(service.name.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(unavailable)?;
    if taken {
        return Err(MarketplaceStoreError::NameTaken(service.name.clone()));
    }
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_SERVICES {
        return Err(MarketplaceStoreError::TooMany);
    }
    if let Some(server) = &service.server {
        takes(tx, server, service).await?;
    }
    sqlx::query(
        "INSERT INTO marketplace_services \
         (id, team, name, template, status, server, port, sealed_password, detail, created_at, image, memory_mb) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(service.id.as_str())
    .bind(service.team.as_str())
    .bind(service.name.as_str())
    .bind(service.template.as_str())
    .bind(service.status.as_str())
    .bind(service.server.as_ref().map(ServerId::as_str))
    .bind(service.port.map(i32::from))
    .bind(&service.sealed_password)
    .bind(&service.detail)
    .bind(millis(service.created_at)?)
    .bind(&service.image)
    .bind(service.memory_mb.map(megabytes))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl MarketplaceStore for PgStores {
    async fn of_team(&self, team: &TeamId) -> Result<Vec<MarketplaceService>, MarketplaceStoreError> {
        let rows: Vec<ServiceRow> = sqlx::query_as(concat!(
            "SELECT ",
            service_columns!(),
            " FROM marketplace_services WHERE team = $1 ORDER BY name"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let links: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT l.service, l.project, l.target FROM marketplace_links l \
             JOIN marketplace_services s ON s.id = l.service WHERE s.team = $1 \
             ORDER BY l.service, l.project, l.target",
        )
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(linked(rows, links))
    }

    async fn find(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let row: Option<ServiceRow> = sqlx::query_as(concat!(
            "SELECT ",
            service_columns!(),
            " FROM marketplace_services WHERE team = $1 AND name = $2"
        ))
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let links = links_of(&self.pool, &row.id).await?;
        Ok(Some(read_service(row, links)?))
    }

    async fn find_id(
        &self,
        team: &TeamId,
        id: &ServiceId,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let row: Option<ServiceRow> = sqlx::query_as(concat!(
            "SELECT ",
            service_columns!(),
            " FROM marketplace_services WHERE team = $1 AND id = $2"
        ))
        .bind(team.as_str())
        .bind(id.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let links = links_of(&self.pool, id.as_str()).await?;
        Ok(Some(read_service(row, links)?))
    }

    async fn create(&self, service: MarketplaceService) -> Result<(), MarketplaceStoreError> {
        let mut tx = begun(self, &service).await?;
        let made = insert(&mut tx, &service).await;
        ended(tx, made.map(Some)).await.map(|_| ())
    }

    async fn change(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        change: ServiceChange,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let changed = match held(&mut tx, team, name).await {
            Ok(Some(mut service)) => match service.apply(change) {
                Ok(()) => write_standing(&mut tx, &service).await.map(|()| Some(service)),
                Err(stands) => Err(MarketplaceStoreError::NotNow(stands)),
            },
            other => other,
        };
        ended(tx, changed).await
    }

    async fn link(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        link: NewLink,
    ) -> Result<Option<Relinked>, MarketplaceStoreError> {
        crate::marketplace_links::link(self, team, name, link).await
    }

    async fn unlink(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        project: &ProjectId,
        targets: &BTreeSet<EnvTarget>,
    ) -> Result<Option<Relinked>, MarketplaceStoreError> {
        crate::marketplace_links::unlink(self, team, name, project, targets).await
    }

    async fn delete(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError> {
        crate::marketplace_links::delete(self, team, name).await
    }

    async fn set_backup_config(&self, config: MarketplaceBackupConfig) -> Result<(), MarketplaceStoreError> {
        crate::marketplace_backups::set_backup_config(self, config).await
    }

    async fn backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
        crate::marketplace_backups::backup_config(&self.pool, team, service).await
    }

    async fn backup_configured_ids(
        &self,
        team: &TeamId,
    ) -> Result<BTreeSet<ServiceId>, MarketplaceStoreError> {
        crate::marketplace_backups::backup_configured_ids(self, team).await
    }

    async fn clear_backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<bool, MarketplaceStoreError> {
        crate::marketplace_backups::clear_backup_config(self, team, service).await
    }

    async fn begin(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: ServiceWorkId,
        work: NewWork,
        now: Timestamp,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let begun = crate::marketplace_work::begin(&mut tx, team, name, id, &work, now).await;
        ended(tx, begun).await
    }

    async fn finish(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        id: &ServiceWorkId,
        end: WorkEnd,
        now: Timestamp,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let finished = crate::marketplace_work::finish(&mut tx, team, name, id, end, now).await;
        ended(tx, finished).await
    }

    async fn backups(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        crate::marketplace_backups::backups(&self.pool, team, service).await
    }

    async fn backups_of_deleted(
        &self,
        team: &TeamId,
        template: &TemplateId,
    ) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        let mut left = crate::marketplace_backups::backups_of_deleted(&self.pool, team).await?;
        left.retain(|record| record.template == *template);
        Ok(left)
    }

    async fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        crate::marketplace_backups::find_backup(self, team, id).await
    }
}
