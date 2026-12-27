//! Reading where a team's apps are, for its servers' routing tables (decision 0265): in Postgres in one statement, in
//! memory store by store.

use weft_adapter_postgres::RoutingPlaces;
use weft_domain::{ProjectId, ServerId, TeamId};
use weft_ports::{
    AbuseStore, CloudStore, DomainStore, EdgeStore, FigureStore, MoveStore, ProjectStore, ServerStore,
    SpreadStore,
};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadRoutingPlaces: Sized {
    /// Where `team`'s apps are and where they go.
    fn routing_places(
        state: &AppState<Self>,
        team: &TeamId,
    ) -> impl Future<Output = Result<RoutingPlaces, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadRoutingPlaces for Postgres {
    async fn routing_places(state: &AppState<Self>, team: &TeamId) -> Result<RoutingPlaces, String> {
        state.servers.routing_places(team).await.map_err(said)
    }
}

impl ReadRoutingPlaces for InMemory {
    /// One after the other, so in an order that is right whatever changes between two reads.
    async fn routing_places(state: &AppState<Self>, team: &TeamId) -> Result<RoutingPlaces, String> {
        let projects = state.projects.list(team).await.map_err(said)?;
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let takedowns = state.reports.taken_down_of(&ids).await.map_err(said)?;
        // Who has the say over an app's memory before what is set aside for it, which it never adds to (`Memory::told`).
        let says = state.servers.says_of(&ids).await.map_err(said)?;
        // The spreads before the placements: a failover that lands between the two makes a spread's server the home, which
        // is then read as both, and never as neither, which would stop the app there (`specs/tla/SpreadTable.tla`). And
        // the moves after both.
        let spreads = state.servers.spreads_of(&ids).await.map_err(said)?;
        let placements = state.servers.placements_of(&ids).await.map_err(said)?;
        let domains = state.custom_domains.of_projects(&ids).await.map_err(said)?;
        let moving = state.servers.moving_in(team).await.map_err(said)?;
        // The team's servers before its edge: read after it, one that took the address in between and then left the pool
        // would seem to have no part in the edge while the address is routed to it (`weft_domain::edge::with_a_part`,
        // `EdgeAddressToldMC.must-fail-edgefirst`).
        let servers = state.servers.list(team).await.map_err(said)?;
        let edge = state.servers.edge(team).await.map_err(said)?;
        // Only an edge asks which servers Weft made.
        let made = match edge {
            Some(_) => state.clouds.servers(team).await.map_err(said)?,
            None => Vec::new(),
        };
        let from: Vec<ServerId> = servers.iter().map(|server| server.id.clone()).collect();
        let last_off = state.servers.last_off(&from, &ids).await.map_err(said)?;
        Ok(RoutingPlaces {
            projects,
            takedowns,
            domains,
            says,
            placements,
            spreads,
            moving,
            last_off,
            servers,
            edge,
            made,
        })
    }
}
