//! Reading what the routing tables of a team's servers are made of, by itself and with what the queue has for a claim
//! (decisions 0043 and 0265): in Postgres in one statement, in memory store by store.

use weft_adapter_postgres::{QueueLook, RoutingPlaces, RoutingRead, RoutingSince};
use weft_domain::{ProjectId, REVOKED_NAMED_FOR, ServerId, TeamId, Timestamp};
use weft_ports::{
    AbuseStore, Clock, CloudStore, DomainStore, EdgeStore, FigureStore, JobQueue, MoveStore, ProjectStore,
    ServerStore, SpreadStore, StorageStore,
};

use crate::routing_openers_reads::openers;
use crate::routing_serving_reads::serving;
use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadRouting: Sized {
    /// Where `team`'s apps are, who may open them and what they serve, with its servers' words of them since `words`.
    fn routing_read(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> impl Future<Output = Result<RoutingRead, String>> + Send
    where
        Self: crate::stores::Stores;

    /// The same, and what the queue has for a claim of one of its servers.
    fn routing_look(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> impl Future<Output = Result<(RoutingRead, QueueLook), String>> + Send
    where
        Self: crate::stores::Stores;
}

pub(crate) fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A revoked link is named as `ShareLinks::named_revoked` asks: dropped as it runs out, it would open its preview at a
/// router whose clock is behind (`ShareLinksMC.must-fail-prompt.cfg`).
fn since(now: Timestamp, words: Timestamp) -> RoutingSince {
    RoutingSince { words, links: now.minus(REVOKED_NAMED_FOR) }
}

impl ReadRouting for Postgres {
    async fn routing_read(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> Result<RoutingRead, String> {
        state.servers.routing_read(team, since(state.clock.now(), words)).await
    }

    async fn routing_look(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> Result<(RoutingRead, QueueLook), String> {
        let now = state.clock.now();
        state.servers.routing_look(team, since(now, words), now).await
    }
}

impl ReadRouting for InMemory {
    async fn routing_read(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> Result<RoutingRead, String> {
        let places = places(state, team).await?;
        let openers = openers(state, team).await?;
        let ids: Vec<ProjectId> = places.projects.iter().map(|project| project.id.clone()).collect();
        let serving = serving(state, team, &ids, words).await?;
        Ok(RoutingRead { places, openers, serving })
    }

    async fn routing_look(
        state: &AppState<Self>,
        team: &TeamId,
        words: Timestamp,
    ) -> Result<(RoutingRead, QueueLook), String> {
        let read = Self::routing_read(state, team, words).await?;
        let ids: Vec<ProjectId> = read.places.projects.iter().map(|project| project.id.clone()).collect();
        let now = state.clock.now();
        let queue = QueueLook {
            waiting: state.jobs.waiting(&ids, now).await.map_err(said)?,
            bucket: state.storage.connection(team).await.map_err(said)?.is_some(),
            to_carry_on: state.jobs.to_carry_on(now),
        };
        Ok((read, queue))
    }
}

/// One after the other, so in an order that is right whatever changes between two reads.
async fn places(state: &AppState<InMemory>, team: &TeamId) -> Result<RoutingPlaces, String> {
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
