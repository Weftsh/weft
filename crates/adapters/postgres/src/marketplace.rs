//! `MarketplaceStore` on Postgres (decision 0214).

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{
    BackupRecord, BackupStatus, MAX_SERVICES, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, ServiceChange, ServiceStatus, TemplateId,
};
use weft_domain::{BackupId, BucketPlace, EnvTarget, ProjectId, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, MarketplaceStoreError, NewLink, Relinked};

use crate::marketplace_links::{held, links_of, read_link};
use crate::{PgStores, corrupt};

pub(super) type ServiceRow =
    (String, String, String, String, String, Option<String>, Option<i32>, Vec<u8>, Option<String>, i64);
pub(super) type BackupConfigRow =
    (String, String, String, String, String, String, String, Vec<u8>, Option<String>, i64);
pub(super) type BackupRow =
    (String, String, String, String, String, Option<i64>, i64, Option<i64>, Option<String>);

pub(super) fn unavailable(error: impl std::fmt::Display) -> MarketplaceStoreError {
    MarketplaceStoreError::Unavailable(error.to_string())
}

pub(super) fn bad(what: &dyn std::fmt::Display) -> MarketplaceStoreError {
    unavailable(corrupt("marketplace", what))
}

pub(super) fn millis(ts: Timestamp) -> Result<i64, MarketplaceStoreError> {
    i64::try_from(ts.as_millis()).map_err(|_| unavailable("the time is beyond what Postgres keeps"))
}

fn from_millis(value: i64) -> Result<Timestamp, MarketplaceStoreError> {
    let ms = u64::try_from(value).map_err(|_| bad(&format!("timestamp {value}")))?;
    Ok(Timestamp::from_millis(ms))
}

pub(super) fn read_service(
    (id, team, name, template, status, server, port, sealed_password, detail, created_at): ServiceRow,
    links: BTreeSet<MarketplaceLink>,
) -> Result<MarketplaceService, MarketplaceStoreError> {
    Ok(MarketplaceService {
        id: ServiceId::parse(&id).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        name: MarketplaceName::parse(&name).map_err(|e| bad(&e))?,
        template: TemplateId::parse(&template).map_err(|e| bad(&e))?,
        status: ServiceStatus::parse(&status).ok_or_else(|| bad(&format!("status {status}")))?,
        server: server.map(|s| ServerId::parse(&s)).transpose().map_err(|e| bad(&e))?,
        port: port.map(|p| u16::try_from(p).map_err(|_| bad(&format!("port {p}")))).transpose()?,
        sealed_password,
        links,
        created_at: from_millis(created_at)?,
        detail,
    })
}

async fn write_status_fields(
    tx: &mut Transaction<'_, Postgres>,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    sqlx::query(
        "UPDATE marketplace_services SET status = $2, server = $3, port = $4, detail = $5 \
         WHERE id = $1 AND team = $6",
    )
    .bind(service.id.as_str())
    .bind(service.status.as_str())
    .bind(service.server.as_ref().map(ServerId::as_str))
    .bind(service.port.map(i32::from))
    .bind(&service.detail)
    .bind(service.team.as_str())
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

pub(super) fn read_backup_config(
    row: BackupConfigRow,
) -> Result<MarketplaceBackupConfig, MarketplaceStoreError> {
    let (service, team, endpoint, region, bucket, prefix, access_key, sealed_secret, schedule, connected_at) =
        row;
    Ok(MarketplaceBackupConfig {
        service: ServiceId::parse(&service).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        place: BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix)).map_err(|e| bad(&e))?,
        access_key,
        sealed_secret,
        schedule,
        connected_at: from_millis(connected_at)?,
    })
}

pub(super) fn read_backup(row: BackupRow) -> Result<BackupRecord, MarketplaceStoreError> {
    let (id, service, team, object_key, status, bytes, created_at, finished_at, detail) = row;
    Ok(BackupRecord {
        id: BackupId::parse(&id).map_err(|e| bad(&e))?,
        service: ServiceId::parse(&service).map_err(|e| bad(&e))?,
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        object_key,
        status: BackupStatus::parse(&status).ok_or_else(|| bad(&format!("backup status {status}")))?,
        bytes: bytes.map(|b| u64::try_from(b).map_err(|_| bad(&format!("bytes {b}")))).transpose()?,
        created_at: from_millis(created_at)?,
        finished_at: finished_at.map(from_millis).transpose()?,
        detail,
    })
}

impl MarketplaceStore for PgStores {
    async fn of_team(&self, team: &TeamId) -> Result<Vec<MarketplaceService>, MarketplaceStoreError> {
        let rows: Vec<ServiceRow> = sqlx::query_as(
            "SELECT id, team, name, template, status, server, port, sealed_password, detail, created_at \
             FROM marketplace_services WHERE team = $1 ORDER BY name",
        )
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
        let mut by_service: BTreeMap<String, BTreeSet<MarketplaceLink>> = BTreeMap::new();
        for (service, project, target) in links {
            by_service.entry(service).or_default().insert(read_link(&project, &target)?);
        }
        rows.into_iter()
            .map(|row| {
                let links = by_service.remove(&row.0).unwrap_or_default();
                read_service(row, links)
            })
            .collect()
    }

    async fn find(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let row: Option<ServiceRow> = sqlx::query_as(
            "SELECT id, team, name, template, status, server, port, sealed_password, detail, created_at \
             FROM marketplace_services WHERE team = $1 AND name = $2",
        )
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let links = links_of(&self.pool, &row.0).await?;
        Ok(Some(read_service(row, links)?))
    }

    async fn find_id(
        &self,
        team: &TeamId,
        id: &ServiceId,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let row: Option<ServiceRow> = sqlx::query_as(
            "SELECT id, team, name, template, status, server, port, sealed_password, detail, created_at \
             FROM marketplace_services WHERE team = $1 AND id = $2",
        )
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
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let lock_key: i64 = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            service.team.hash(&mut h);
            (h.finish() as i64) ^ 0x6d_6b_74_70 // "mktp"
        };
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM marketplace_services WHERE team = $1")
            .bind(service.team.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?;
        if count.0 as usize >= MAX_SERVICES {
            return Err(MarketplaceStoreError::TooMany);
        }
        let inserted = sqlx::query(
            "INSERT INTO marketplace_services \
             (id, team, name, template, status, server, port, sealed_password, detail, created_at) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT (team, name) DO NOTHING",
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
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        if inserted.rows_affected() == 0 {
            return Err(MarketplaceStoreError::NameTaken(service.name));
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    async fn change(
        &self,
        team: &TeamId,
        name: &MarketplaceName,
        change: ServiceChange,
    ) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let Some(mut service) = held(&mut tx, team, name).await? else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(None);
        };
        service.apply(change);
        write_status_fields(&mut tx, &service).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(service))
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
        service: &ServiceId,
    ) -> Result<Option<MarketplaceBackupConfig>, MarketplaceStoreError> {
        crate::marketplace_backups::backup_config(self, service).await
    }

    async fn backup_configured_ids(
        &self,
        team: &TeamId,
    ) -> Result<std::collections::BTreeSet<ServiceId>, MarketplaceStoreError> {
        crate::marketplace_backups::backup_configured_ids(self, team).await
    }

    async fn clear_backup_config(
        &self,
        team: &TeamId,
        service: &ServiceId,
    ) -> Result<bool, MarketplaceStoreError> {
        crate::marketplace_backups::clear_backup_config(self, team, service).await
    }

    async fn add_backup(&self, backup: BackupRecord) -> Result<(), MarketplaceStoreError> {
        crate::marketplace_backups::add_backup(self, backup).await
    }

    async fn backups(&self, service: &ServiceId) -> Result<Vec<BackupRecord>, MarketplaceStoreError> {
        crate::marketplace_backups::backups(self, service).await
    }

    async fn update_backup(
        &self,
        team: &TeamId,
        service: &ServiceId,
        id: &BackupId,
        update: weft_domain::marketplace::BackupUpdate,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        crate::marketplace_backups::update_backup(self, team, service, id, update).await
    }

    async fn find_backup(
        &self,
        team: &TeamId,
        id: &BackupId,
    ) -> Result<Option<BackupRecord>, MarketplaceStoreError> {
        crate::marketplace_backups::find_backup(self, team, id).await
    }
}
