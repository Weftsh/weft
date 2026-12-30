//! Reading what a team's apps serve, for its servers' routing tables, from the stores in memory one by one. On Postgres it
//! is in the one statement of `routing_reads.rs`.

use weft_adapter_postgres::{RoutingPlaces, RoutingServices, RoutingServing};
use weft_domain::marketplace::BackupKey;
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeploymentStore, GoneServices, MarketplaceStore, PublishedNameStore};

use crate::routing_reads::said;
use crate::state::AppState;
use crate::stores::InMemory;

/// What the projects of `places`, all of `team`'s, serve, with what the team's servers said of their apps since `since`,
/// where any production in `places` spreads. The spreads are not looked at again: were the last one over by now, the table
/// would hold it still, and name its home as running nothing.
pub(crate) async fn serving(
    state: &AppState<InMemory>,
    team: &TeamId,
    places: &RoutingPlaces,
    since: Timestamp,
) -> Result<RoutingServing, String> {
    let projects: Vec<ProjectId> = places.projects.iter().map(|project| project.id.clone()).collect();
    let words = if places.spreads.is_empty() {
        Vec::new()
    } else {
        state.app_states.read(team, since).await.map_err(said)?
    };
    Ok(RoutingServing {
        routed: state.deployments.routed(&projects).await.map_err(said)?,
        names: state.servers.published_names_of(team).await.map_err(said)?,
        words,
        services: services(state, team, places).await?,
    })
}

/// `team`'s services, without their passwords. What was deleted is read first, as `Marketplace::on_server` reads it.
async fn services(
    state: &AppState<InMemory>,
    team: &TeamId,
    places: &RoutingPlaces,
) -> Result<RoutingServices, String> {
    let mut gone = Vec::new();
    for server in &places.servers {
        let theirs = state.marketplace.to_remove(team, &server.id).await.map_err(said)?;
        gone.extend(theirs.into_iter().map(|service| (service, server.id.clone())));
    }
    gone.sort();
    let mut services = state.marketplace.of_team(team).await.map_err(said)?;
    let mut buckets = Vec::new();
    for service in &mut services {
        service.sealed_password.clear();
        if service.work.is_some() {
            let config = state.marketplace.backup_config(team, &service.id).await.map_err(said)?;
            let Some(config) = config else { continue };
            let teams = match config.key {
                BackupKey::Teams { .. } => state.storage(team).connection().await.map_err(said)?,
                BackupKey::Own { .. } => None,
            };
            let teams = teams.map(|connected| connected.connected_at);
            buckets.push((service.id.clone(), config.connected_at, teams));
        }
    }
    buckets.sort();
    Ok(RoutingServices { services, gone, buckets })
}
