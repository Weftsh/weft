//! Backups and restores begun and ended on Postgres (decision 0214): the domain's own steps on the service as its row is
//! held, with the record of the backup they are of, in the transaction they are given.

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, NewWork, WorkEnd};
use weft_domain::{ServerId, ServiceWorkId, TeamId, Timestamp};
use weft_ports::{Finished, MarketplaceStoreError};

use crate::marketplace::{bad, millis, unavailable};
use crate::marketplace_backups::{add_backup, end_backup};
use crate::marketplace_links::{held, remove};

type Tx<'a> = Transaction<'a, Postgres>;

/// Writes where a service stands: all of it but its links, its password and who it is.
pub(super) async fn write_standing(
    tx: &mut Tx<'_>,
    service: &MarketplaceService,
) -> Result<(), MarketplaceStoreError> {
    let work = service.work.as_ref();
    let last = work.and_then(|work| Some((work, work.last?)));
    sqlx::query(
        "UPDATE marketplace_services SET status = $3, server = $4, port = $5, detail = $6, work = $7, \
         work_backup = $8, work_until = $9, last_work = $10, last_redeploy = $11 WHERE id = $1 AND team = $2",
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
    .bind(last.map(|(work, _)| work.id.as_str()))
    .bind(last.map(|(_, deletion)| deletion.redeploy))
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

/// The team's service of that name, its row held, with work past its end over.
pub(super) async fn settled(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
    now: Timestamp,
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let Some(mut service) = held(tx, team, name).await? else { return Ok(None) };
    if let Some(ended) = service.settle(now) {
        end_backup(tx, team, &service.id, &ended).await?;
    }
    Ok(Some(service))
}

pub(super) async fn begin(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
    id: ServiceWorkId,
    work: &NewWork,
    now: Timestamp,
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let Some(mut service) = settled(tx, team, name, now).await? else { return Ok(None) };
    service.begin(id, work, now).map_err(MarketplaceStoreError::NotNow)?;
    if let Some(record) = work.record() {
        add_backup(tx, record).await?;
    }
    write_standing(tx, &service).await?;
    Ok(Some(service))
}

pub(super) async fn finish(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
    id: &ServiceWorkId,
    end: WorkEnd,
    now: Timestamp,
) -> Result<Option<Finished>, MarketplaceStoreError> {
    let Some(mut service) = settled(tx, team, name, now).await? else { return Ok(None) };
    let Some(record) = service.finish(id, end, now) else { return Ok(None) };
    let kept = match &record {
        Some(ended) => end_backup(tx, team, &service.id, ended).await?,
        None => false,
    };
    if let Some(deletion) = record.and_then(|ended| ended.deletes()) {
        if !kept {
            return Err(bad(&format!("the last backup of {}, whose record is gone", service.id)));
        }
        let taken = remove(tx, &service).await?;
        return Ok(Some(Finished::Deleted { taken, deletion }));
    }
    write_standing(tx, &service).await?;
    Ok(Some(Finished::There(Box::new(service))))
}
