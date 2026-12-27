//! Reading who may open a team's apps, for its servers' routing tables, from the stores in memory one by one. On Postgres
//! it is in the one statement of `routing_reads.rs`.

use weft_adapter_postgres::RoutingOpeners;
use weft_domain::{ProjectId, TeamId};
use weft_ports::{BypassStore, NetworkStore, ProjectStore};

use crate::routing_reads::said;
use crate::state::AppState;
use crate::stores::InMemory;

/// Who may open `team`'s apps, and the revoked links that a table built now names.
pub(crate) async fn openers(state: &AppState<InMemory>, team: &TeamId) -> Result<RoutingOpeners, String> {
    let projects = state.projects.list(team).await.map_err(said)?;
    let ids: Vec<ProjectId> = projects.into_iter().map(|project| project.id).collect();
    Ok(RoutingOpeners {
        revoked: state.share_links().named_revoked(&ids).await.map_err(said)?,
        bypass: state.bypass_tokens.of_projects(&ids).await.map_err(said)?,
        members: state.accounts().members(team).await.map_err(said)?,
        networks: state.networks.of_team(team).await.map_err(said)?,
    })
}
