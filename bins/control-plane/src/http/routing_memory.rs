//! How much memory is set aside on one server for each of its team's apps, as its routing table and its build jobs say
//! it to its agent (decision 0257): one rule for both, so a process has from its start what its routes say later.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use weft_domain::{EnvTarget, JobKind, Move, MovePart, Placement, Project, ProjectId, ServerId, Spread};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The megabytes one server sets aside for each app, a project's production or its previews.
#[derive(Debug, Default)]
pub(super) struct Memory(BTreeMap<(ProjectId, EnvTarget), u64>);

impl Memory {
    /// What `server` sets aside, by where its team's apps are placed, spread and moving. An app it only passes on has
    /// nothing here. Otherwise the placement's figure comes first, also while the app leaves, then the spread's, then
    /// what a move to `server` booked. `moving` is read after `placements`: one that switches in between is placed
    /// where it was still, and has its move's figure.
    pub(super) fn on(
        server: &ServerId,
        placements: &[Placement],
        spreads: &[Spread],
        moving: &[Move],
    ) -> Self {
        let mut aside = BTreeMap::new();
        // The figure that comes first is put in last, over the others.
        for coming in moving.iter().filter(|m| &m.to == server && m.phase.in_flight()) {
            aside.insert((coming.project.clone(), coming.environment), coming.memory_mb);
        }
        for spread in spreads.iter().filter(|s| &s.server == server && s.phase.runs()) {
            aside.insert((spread.project.clone(), EnvTarget::Production), spread.memory_mb);
        }
        for placed in placements.iter().filter(|p| &p.server == server) {
            aside.insert((placed.project.clone(), placed.environment), placed.memory_mb);
        }
        for gone in moving.iter().filter(|m| m.part_of(server) == Some(MovePart::Forwarding)) {
            aside.remove(&(gone.project.clone(), gone.environment));
        }
        Self(aside)
    }

    /// The figure of the app `project`'s `environment`, where the server sets something aside for it.
    pub(super) fn of(&self, project: &ProjectId, environment: EnvTarget) -> Option<NonZeroU64> {
        self.0.get(&(project.clone(), environment)).copied().and_then(NonZeroU64::new)
    }
}

/// The figure of a build job of `project`, of this `kind`, handed to `server`: that of the apps it `runs_as`. None for a
/// prebuild, since nothing of it runs there. Read once the build is claimed, since the claim may place the app.
pub(super) async fn for_job<S: Stores>(
    state: &AppState<S>,
    project: Option<&Project>,
    server: &ServerId,
    kind: &JobKind,
    runs_as: &[EnvTarget],
) -> Result<Option<NonZeroU64>, Failure> {
    match project.filter(|_| !kind.is_ahead()) {
        Some(project) => aside_for(state, project, server, runs_as).await,
        None => Ok(None),
    }
}

/// What `server` sets aside for a build of `project` that `runs_as` these apps: production's figure where that is one of
/// them and has one here, as `RoutingTable::memory_of` has it of the routes. The spreads are read before the
/// placements, as for a table (`specs/tla/SpreadTable.tla`), and the moves last.
async fn aside_for<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    server: &ServerId,
    runs_as: &[EnvTarget],
) -> Result<Option<NonZeroU64>, Failure> {
    let of = std::slice::from_ref(&project.id);
    let spreads = state.servers.spreads_of(of).await.map_err(unavailable)?;
    let placements = state.servers.placements_of(of).await.map_err(unavailable)?;
    let moving = state.servers.moving_in(&project.team).await.map_err(unavailable)?;
    let memory = Memory::on(server, &placements, &spreads, &moving);
    let production_first = [EnvTarget::Production, EnvTarget::Preview];
    Ok(production_first
        .into_iter()
        .filter(|app| runs_as.contains(app))
        .find_map(|app| memory.of(&project.id, app)))
}

#[cfg(test)]
#[path = "routing_memory_tests.rs"]
mod tests;
