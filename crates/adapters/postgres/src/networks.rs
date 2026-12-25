//! `NetworkStore` on Postgres (decision 0167). A network is a row of `networks` and its projects rows of
//! `network_projects`. A change locks the network's row, reads it whole, applies the domain's change and writes what it
//! became, all in one transaction, so two changes at once both land; a new network counts the team's under an advisory
//! lock for the team, so two at once never pass `MAX_NETWORKS`.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{Postgres, Transaction};
use weft_domain::network::{MAX_NETWORKS, Network, NetworkChange, NetworkName};
use weft_domain::{ProjectId, TeamId};
use weft_ports::{NetworkStore, NetworkStoreError};

use crate::{PgStores, corrupt, readable};

fn unavailable(error: impl std::fmt::Display) -> NetworkStoreError {
    NetworkStoreError::Unavailable(error.to_string())
}

macro_rules! network_columns {
    () => {
        "name, previews_reach_production"
    };
}
pub(crate) use network_columns;

/// The columns of `network_projects` that `assemble` takes.
macro_rules! network_project_columns {
    () => {
        "network, project"
    };
}
pub(crate) use network_project_columns;

/// A team's networks from their rows and their projects' rows.
pub(crate) fn assemble(
    team: &TeamId,
    networks: Vec<(String, bool)>,
    members: Vec<(String, String)>,
) -> Vec<Network> {
    let mut held: BTreeMap<String, BTreeSet<ProjectId>> = BTreeMap::new();
    let members = readable(members, |(network, project)| {
        ProjectId::parse(&project)
            .map(|project| (network, project))
            .map_err(|e| corrupt("network_projects", e))
    });
    for (network, project) in members {
        held.entry(network).or_default().insert(project);
    }
    readable(networks, |(name, previews_reach_production)| {
        let projects = held.remove(&name).unwrap_or_default();
        let name = NetworkName::parse(&name).map_err(|e| corrupt("networks", e))?;
        Ok::<_, String>(Network { team: team.clone(), name, projects, previews_reach_production })
    })
}

async fn members(
    tx: &mut Transaction<'_, Postgres>,
    team: &TeamId,
    name: &NetworkName,
) -> Result<Vec<(String, String)>, NetworkStoreError> {
    sqlx::query_as(concat!(
        "SELECT ",
        network_project_columns!(),
        " FROM network_projects WHERE team = $1 AND network = $2 ORDER BY project"
    ))
    .bind(team.as_str())
    .bind(name.as_str())
    .fetch_all(&mut **tx)
    .await
    .map_err(unavailable)
}

/// Writes `network` as it now is over the rows the transaction holds locked.
async fn write(tx: &mut Transaction<'_, Postgres>, network: &Network) -> Result<(), NetworkStoreError> {
    let projects: Vec<&str> = network.projects.iter().map(ProjectId::as_str).collect();
    let (team, name) = (network.team.as_str(), network.name.as_str());
    sqlx::query("UPDATE networks SET previews_reach_production = $3 WHERE team = $1 AND name = $2")
        .bind(team)
        .bind(name)
        .bind(network.previews_reach_production)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query("DELETE FROM network_projects WHERE team = $1 AND network = $2 AND NOT (project = ANY($3))")
        .bind(team)
        .bind(name)
        .bind(&projects)
        .execute(&mut **tx)
        .await
        .map_err(unavailable)?;
    sqlx::query(
        "INSERT INTO network_projects (team, network, project) SELECT $1, $2, unnest($3::text[]) \
         ON CONFLICT DO NOTHING",
    )
    .bind(team)
    .bind(name)
    .bind(&projects)
    .execute(&mut **tx)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl NetworkStore for PgStores {
    async fn of_team(&self, team: &TeamId) -> Result<Vec<Network>, NetworkStoreError> {
        let networks: Vec<(String, bool)> = sqlx::query_as(concat!(
            "SELECT ",
            network_columns!(),
            " FROM networks WHERE team = $1 ORDER BY name"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        let members: Vec<(String, String)> = sqlx::query_as(concat!(
            "SELECT ",
            network_project_columns!(),
            " FROM network_projects WHERE team = $1 ORDER BY network, project"
        ))
        .bind(team.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(assemble(team, networks, members))
    }

    async fn find(&self, team: &TeamId, name: &NetworkName) -> Result<Option<Network>, NetworkStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row: Option<(String, bool)> = sqlx::query_as(concat!(
            "SELECT ",
            network_columns!(),
            " FROM networks WHERE team = $1 AND name = $2"
        ))
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let members = members(&mut tx, team, name).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(assemble(team, row.into_iter().collect(), members).pop())
    }

    async fn create(&self, network: Network) -> Result<(), NetworkStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('networks:' || $1, 0))")
            .bind(network.team.as_str())
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (taken, count): (bool, i64) =
            sqlx::query_as("SELECT bool_or(name = $2) IS TRUE, count(*) FROM networks WHERE team = $1")
                .bind(network.team.as_str())
                .bind(network.name.as_str())
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
        let refused = if taken {
            Some(NetworkStoreError::NameTaken(network.name.clone()))
        } else if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_NETWORKS {
            Some(NetworkStoreError::TooMany)
        } else {
            None
        };
        if let Some(refused) = refused {
            tx.rollback().await.map_err(unavailable)?;
            return Err(refused);
        }
        sqlx::query("INSERT INTO networks (team, name, previews_reach_production) VALUES ($1, $2, $3)")
            .bind(network.team.as_str())
            .bind(network.name.as_str())
            .bind(network.previews_reach_production)
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        write(&mut tx, &network).await?;
        tx.commit().await.map_err(unavailable)
    }

    async fn change(
        &self,
        team: &TeamId,
        name: &NetworkName,
        change: NetworkChange,
    ) -> Result<Option<Network>, NetworkStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let row: Option<(String, bool)> = sqlx::query_as(concat!(
            "SELECT ",
            network_columns!(),
            " FROM networks WHERE team = $1 AND name = $2 FOR UPDATE"
        ))
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        if row.is_none() {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(None);
        }
        let members = members(&mut tx, team, name).await?;
        let Some(mut network) = assemble(team, row.into_iter().collect(), members).pop() else {
            tx.rollback().await.map_err(unavailable)?;
            return Ok(None);
        };
        if let Err(refused) = network.apply(change) {
            // Rolled back here, not on drop: a dropped transaction's ROLLBACK waits for a task to send it, holding
            // the row (CLAUDE.md, "Known fixes").
            tx.rollback().await.map_err(unavailable)?;
            return Err(refused.into());
        }
        write(&mut tx, &network).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(Some(network))
    }

    async fn delete(&self, team: &TeamId, name: &NetworkName) -> Result<bool, NetworkStoreError> {
        let deleted = sqlx::query("DELETE FROM networks WHERE team = $1 AND name = $2")
            .bind(team.as_str())
            .bind(name.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(deleted.rows_affected() > 0)
    }
}
