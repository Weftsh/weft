//! Backups and restores begun and ended on Postgres (decision 0214): the domain's own steps on the service as its row is
//! held, with the record of the backup they are of, in the transaction they are given.

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, NewWork, WorkEnd};
use weft_domain::{ServiceWorkId, TeamId, Timestamp};
use weft_ports::MarketplaceStoreError;

use crate::marketplace::write_standing;
use crate::marketplace_backups::{add_backup, end_backup};
use crate::marketplace_links::held;

type Tx<'a> = Transaction<'a, Postgres>;

/// The team's service of that name, its row held, with work past its end over.
pub(super) async fn settled(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
    now: Timestamp,
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let Some(mut service) = held(tx, team, name).await? else { return Ok(None) };
    if let Some(ended) = service.settle(now) {
        end_backup(tx, team, &service.id, ended).await?;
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
    if let NewWork::Backup(record) = work {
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
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let Some(mut service) = settled(tx, team, name, now).await? else { return Ok(None) };
    let Some(record) = service.finish(id, end, now) else { return Ok(None) };
    if let Some(ended) = record {
        end_backup(tx, team, &service.id, ended).await?;
    }
    write_standing(tx, &service).await?;
    Ok(Some(service))
}
