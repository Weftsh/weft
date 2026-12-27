//! Reading what a team's apps serve, for its servers' routing tables, from the stores in memory one by one. On Postgres it
//! is in the one statement of `routing_reads.rs`.

use weft_adapter_postgres::{RoutingPlaces, RoutingServing};
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeploymentStore, PublishedNameStore};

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
    })
}
