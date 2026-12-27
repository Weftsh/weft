//! Reading what a team's apps serve, for its servers' routing tables, from the stores in memory one by one. On Postgres it
//! is in the one statement of `routing_reads.rs`.

use weft_adapter_postgres::RoutingServing;
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AppStateStore, DeploymentStore, PublishedNameStore, SpreadStore};

use crate::routing_reads::said;
use crate::state::AppState;
use crate::stores::InMemory;

/// What `projects`, all of `team`'s, serve, with what the team's servers said of their apps since `since`, where any
/// production of the team spreads.
pub(crate) async fn serving(
    state: &AppState<InMemory>,
    team: &TeamId,
    projects: &[ProjectId],
    since: Timestamp,
) -> Result<RoutingServing, String> {
    let spreads = state.servers.spreads_of(projects).await.map_err(said)?;
    let words = if spreads.is_empty() {
        Vec::new()
    } else {
        state.app_states.read(team, since).await.map_err(said)?
    };
    Ok(RoutingServing {
        routed: state.deployments.routed(projects).await.map_err(said)?,
        names: state.servers.published_names_of(team).await.map_err(said)?,
        words,
    })
}
