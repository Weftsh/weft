//! Reading who may open a team's apps, for its servers' routing tables (decision 0265): in Postgres in one statement, in
//! memory store by store.

use weft_adapter_postgres::RoutingOpeners;
use weft_domain::{ProjectId, REVOKED_NAMED_FOR, TeamId};
use weft_ports::{BypassStore, Clock, NetworkStore, ProjectStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadRoutingOpeners: Sized {
    /// Who may open `team`'s apps, and the revoked links that a table built now names.
    fn routing_openers(
        state: &AppState<Self>,
        team: &TeamId,
    ) -> impl Future<Output = Result<RoutingOpeners, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadRoutingOpeners for Postgres {
    async fn routing_openers(state: &AppState<Self>, team: &TeamId) -> Result<RoutingOpeners, String> {
        // As `ShareLinks::named_revoked` asks: dropped as it runs out, a revoked link would open its preview at a router
        // whose clock is behind (`ShareLinksMC.must-fail-prompt.cfg`).
        let ends_after = state.clock.now().minus(REVOKED_NAMED_FOR);
        state.share_links.routing_openers(team, ends_after).await.map_err(said)
    }
}

impl ReadRoutingOpeners for InMemory {
    async fn routing_openers(state: &AppState<Self>, team: &TeamId) -> Result<RoutingOpeners, String> {
        let projects = state.projects.list(team).await.map_err(said)?;
        let ids: Vec<ProjectId> = projects.into_iter().map(|project| project.id).collect();
        Ok(RoutingOpeners {
            revoked: state.share_links().named_revoked(&ids).await.map_err(said)?,
            bypass: state.bypass_tokens.of_projects(&ids).await.map_err(said)?,
            members: state.accounts().members(team).await.map_err(said)?,
            networks: state.networks.of_team(team).await.map_err(said)?,
        })
    }
}
