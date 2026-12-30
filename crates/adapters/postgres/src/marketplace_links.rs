//! Linking a marketplace service to a project, taking the link away, and deleting the service (decision 0214): each
//! changes the links and the variables they wrote in one transaction that holds the service's row, so none is left half
//! made. A variable a service wrote names it (`env_vars.service`), and nothing here touches one that does not.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{Postgres, Transaction};
use weft_domain::marketplace::{MarketplaceLink, MarketplaceName, MarketplaceService, ServiceChange};
use weft_domain::{EnvTarget, ProjectId, ServerId, ServiceId, TeamId};
use weft_ports::{Deletes, MarketplaceStoreError, NewLink, Relinked, StoredEnv};

use crate::marketplace::{ServiceRow, bad, ended, millis, read_service, service_columns, unavailable};
use crate::marketplace_backups::leave_backups;
use crate::marketplace_gone::remember;
use crate::marketplace_work::write_standing;
use crate::{PgStores, readable};

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn read_link(project: &str, target: &str) -> Result<MarketplaceLink, MarketplaceStoreError> {
    Ok(MarketplaceLink {
        project: ProjectId::parse(project).map_err(|e| bad(&e))?,
        target: EnvTarget::parse(target).map_err(|e| bad(&e))?,
    })
}

/// Each of `rows` that reads, with those of the `links` (service, project, environment) that are its own.
pub(super) fn linked(rows: Vec<ServiceRow>, links: Vec<(String, String, String)>) -> Vec<MarketplaceService> {
    let mut by_service: BTreeMap<String, BTreeSet<MarketplaceLink>> = BTreeMap::new();
    let links = readable(links, |(service, project, target)| {
        read_link(&project, &target).map(|link| (service, link))
    });
    for (service, link) in links {
        by_service.entry(service).or_default().insert(link);
    }
    readable(rows, |row| {
        let links = by_service.remove(&row.id).unwrap_or_default();
        read_service(row, links)
    })
}

pub(super) async fn links_of(
    executor: impl sqlx::Executor<'_, Database = Postgres>,
    service: &str,
) -> Result<BTreeSet<MarketplaceLink>, MarketplaceStoreError> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT project, target FROM marketplace_links WHERE service = $1")
            .bind(service)
            .fetch_all(executor)
            .await
            .map_err(unavailable)?;
    Ok(readable(rows, |(project, target)| read_link(&project, &target)).into_iter().collect())
}

/// The team's service of that name, its row held until the transaction ends.
pub(super) async fn held(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let row: Option<ServiceRow> = sqlx::query_as(concat!(
        "SELECT ",
        service_columns!(),
        " FROM marketplace_services WHERE team = $1 AND name = $2 FOR UPDATE"
    ))
    .bind(team.as_str())
    .bind(name.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let Some(row) = row else { return Ok(None) };
    let links = links_of(&mut **tx, &row.id).await?;
    read_service(row, links).map(Some)
}

/// Writes what `server` says of the team's service of that id, its row held from the look to the end.
pub(super) async fn change(
    tx: &mut Tx<'_>,
    team: &TeamId,
    service: &ServiceId,
    server: &ServerId,
    change: ServiceChange,
) -> Result<Option<MarketplaceService>, MarketplaceStoreError> {
    let row: Option<ServiceRow> = sqlx::query_as(concat!(
        "SELECT ",
        service_columns!(),
        " FROM marketplace_services WHERE team = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(team.as_str())
    .bind(service.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    let Some(row) = row else { return Ok(None) };
    let links = links_of(&mut **tx, &row.id).await?;
    let mut service = read_service(row, links)?;
    if !service.hears(server) {
        return Ok(None);
    }
    service.apply(server, change).map_err(MarketplaceStoreError::NotNow)?;
    write_standing(tx, &service).await?;
    Ok(Some(service))
}

pub(super) async fn link(
    stores: &PgStores,
    team: &TeamId,
    name: &MarketplaceName,
    link: NewLink,
) -> Result<Option<Relinked>, MarketplaceStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    let linked = match held(&mut tx, team, name).await {
        Ok(Some(service)) => write(&mut tx, service, &link).await.map(Some),
        other => other.map(|_| None),
    };
    ended(tx, linked).await
}

async fn write(
    tx: &mut Tx<'_>,
    mut service: MarketplaceService,
    link: &NewLink,
) -> Result<Relinked, MarketplaceStoreError> {
    // Held against its deletion, which takes the row for itself and so comes before all of this or after it: a link or
    // a variable written for a project that is gone would stay for good. And against another service's link, which would
    // look at the ports beside this one and find neither (`specs/tla/ServiceLinks.tla`). What only names the project, as a
    // variable or a deployment does, goes on.
    let project: Option<(String,)> =
        sqlx::query_as("SELECT id FROM projects WHERE id = $1 AND team = $2 FOR NO KEY UPDATE")
            .bind(link.project.as_str())
            .bind(service.team.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(unavailable)?;
    if project.is_none() {
        return Err(MarketplaceStoreError::NoProject);
    }
    let mut changed = BTreeSet::new();
    for variable in &link.variables {
        if write_variable(tx, &service.id, &link.project, variable).await? {
            changed.insert(variable.target);
        }
    }
    // After the variables, whose refusal says more. What was written goes with the transaction.
    let others = linked_to(tx, &link.project).await?;
    if let Some(taken) = service.port_taken(&link.project, &link.targets, &others) {
        return Err(MarketplaceStoreError::PortTaken(taken));
    }
    for target in &link.targets {
        sqlx::query(
            "INSERT INTO marketplace_links (service, project, target) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(service.id.as_str())
        .bind(link.project.as_str())
        .bind(target.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
        service.links.insert(MarketplaceLink { project: link.project.clone(), target: *target });
    }
    Ok(Relinked { service, changed })
}

/// The services linked to `project`, by name, each with its links to it.
async fn linked_to(
    tx: &mut Tx<'_>,
    project: &ProjectId,
) -> Result<Vec<MarketplaceService>, MarketplaceStoreError> {
    let rows: Vec<ServiceRow> = sqlx::query_as(concat!(
        "SELECT ",
        service_columns!(),
        " FROM marketplace_services WHERE id IN (SELECT service FROM marketplace_links WHERE project = $1) \
         ORDER BY name"
    ))
    .bind(project.as_str())
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)?;
    let links: Vec<(String, String, String)> =
        sqlx::query_as("SELECT service, project, target FROM marketplace_links WHERE project = $1")
            .bind(project.as_str())
            .fetch_all(&mut **tx)
            .await
            .map_err(unavailable)?;
    Ok(linked(rows, links))
}

/// Writes `variable` where the project has none of its name; whether it did. The service's own stays as it is.
async fn write_variable(
    tx: &mut Tx<'_>,
    service: &ServiceId,
    project: &ProjectId,
    variable: &StoredEnv,
) -> Result<bool, MarketplaceStoreError> {
    let written = sqlx::query(
        "INSERT INTO env_vars (project, name, target, sealed, write_only, updated_at, service) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (project, name, target) DO NOTHING",
    )
    .bind(project.as_str())
    .bind(variable.name.as_str())
    .bind(variable.target.as_str())
    .bind(&variable.sealed)
    .bind(variable.write_only)
    .bind(millis(variable.updated_at)?)
    .bind(service.as_str())
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    if written.rows_affected() > 0 {
        return Ok(true);
    }
    let there: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT service FROM env_vars WHERE project = $1 AND name = $2 AND target = $3 FOR UPDATE",
    )
    .bind(project.as_str())
    .bind(variable.name.as_str())
    .bind(variable.target.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(unavailable)?;
    match there {
        Some((Some(by),)) if by == service.as_str() => Ok(false),
        Some((by,)) => Err(MarketplaceStoreError::VariableTaken {
            name: variable.name.clone(),
            target: variable.target,
            by: by.map(|by| ServiceId::parse(&by)).transpose().map_err(|e| bad(&e))?,
        }),
        None => Err(unavailable("the project's variables changed meanwhile: link it again")),
    }
}

pub(super) async fn unlink(
    stores: &PgStores,
    team: &TeamId,
    name: &MarketplaceName,
    project: &ProjectId,
    targets: &BTreeSet<EnvTarget>,
) -> Result<Option<Relinked>, MarketplaceStoreError> {
    let mut tx = stores.pool.begin().await.map_err(unavailable)?;
    let Some(mut service) = held(&mut tx, team, name).await? else {
        tx.rollback().await.map_err(unavailable)?;
        return Ok(None);
    };
    let targets_as_kept: Vec<&str> = targets.iter().map(|target| target.as_str()).collect();
    let taken: Vec<(String, String)> = sqlx::query_as(
        "DELETE FROM env_vars WHERE service = $1 AND project = $2 AND target = ANY($3) RETURNING project, target",
    )
    .bind(service.id.as_str())
    .bind(project.as_str())
    .bind(&targets_as_kept)
    .fetch_all(&mut *tx)
    .await
    .map_err(unavailable)?;
    sqlx::query("DELETE FROM marketplace_links WHERE service = $1 AND project = $2 AND target = ANY($3)")
        .bind(service.id.as_str())
        .bind(project.as_str())
        .bind(&targets_as_kept)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    service.links.retain(|link| link.project != *project || !targets.contains(&link.target));
    let changed = readable(taken, |(project, target)| read_link(&project, &target).map(|link| link.target));
    Ok(Some(Relinked { service, changed: changed.into_iter().collect() }))
}

pub(super) async fn delete(
    tx: &mut Tx<'_>,
    team: &TeamId,
    name: &MarketplaceName,
    which: Deletes,
) -> Result<Option<BTreeSet<MarketplaceLink>>, MarketplaceStoreError> {
    let Some(service) = held(tx, team, name).await? else { return Ok(None) };
    if which == Deletes::NeverRan && !service.never_ran() {
        return Err(MarketplaceStoreError::NotNow(service.status));
    }
    remove(tx, &service).await.map(Some)
}

/// Removes `service`, whose row is held, and says where the variables it wrote were: the one way a service goes.
pub(super) async fn remove(
    tx: &mut Tx<'_>,
    service: &MarketplaceService,
) -> Result<BTreeSet<MarketplaceLink>, MarketplaceStoreError> {
    let taken: Vec<(String, String)> =
        sqlx::query_as("DELETE FROM env_vars WHERE service = $1 RETURNING project, target")
            .bind(service.id.as_str())
            .fetch_all(&mut **tx)
            .await
            .map_err(unavailable)?;
    // Its links and its bucket's key go with the row.
    sqlx::query("DELETE FROM marketplace_services WHERE id = $1 AND team = $2")
        .bind(service.id.as_str())
        .bind(service.team.as_str())
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    remember(tx, service).await?;
    leave_backups(tx, &service.team).await?;
    Ok(readable(taken, |(project, target)| read_link(&project, &target)).into_iter().collect())
}
