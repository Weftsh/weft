//! How much memory one server holds each of its team's apps to, as its routing table and its build jobs say it to its
//! agent (decision 0257): one rule for both, so a process has from its start what its routes say later. It is what is
//! set aside there, or less once a deploy that was given less is live (`Told` in `specs/tla/AppMemory.tla`, and in
//! `SpreadMemory.tla` for a production on several servers).

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use weft_domain::{
    AppSay, EnvTarget, JobKind, Move, MovePart, Placement, Project, ProjectId, ServerId, Spread, routed_as,
};
use weft_ports::{DeploymentStore, FigureStore, MoveStore, Routed, ServerStore, SpreadStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The megabytes one server holds each app to, a project's production or its previews.
#[derive(Debug, Default)]
pub(super) struct Memory(BTreeMap<(ProjectId, EnvTarget), Aside>);

#[derive(Debug, Clone, Copy)]
struct Aside {
    memory_mb: u64,
    /// Whether a move of the app holds it there and nothing of it is placed or spread there yet.
    booked: bool,
}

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
        let there = |memory_mb| Aside { memory_mb, booked: false };
        // The figure that comes first is put in last, over the others.
        for coming in moving.iter().filter(|m| &m.to == server && m.phase.in_flight()) {
            let booked = Aside { memory_mb: coming.memory_mb, booked: true };
            aside.insert((coming.project.clone(), coming.environment), booked);
        }
        for spread in spreads.iter().filter(|s| &s.server == server && s.phase.runs()) {
            aside.insert((spread.project.clone(), EnvTarget::Production), there(spread.memory_mb));
        }
        for placed in placements.iter().filter(|p| &p.server == server) {
            aside.insert((placed.project.clone(), placed.environment), there(placed.memory_mb));
        }
        for gone in moving.iter().filter(|m| m.part_of(server) == Some(MovePart::Forwarding)) {
            aside.remove(&(gone.project.clone(), gone.environment));
        }
        Self(aside)
    }

    /// The same, but for each app placed or spread here whose deploy with the say is live and has a figure of its own:
    /// that one, where it is less. `says` is read before the placements and the spreads, and what is live is what `routed`
    /// names. Whatever changed between the reads, it is never more than was set aside.
    pub(super) fn told(mut self, says: &[AppSay], routed: &[Routed]) -> Self {
        for app in says.iter().filter(|app| app.say.own && is_live(app, routed)) {
            self.hold(app);
        }
        self
    }

    /// Holds `app` to the figure of its deploy with the say, where it is placed or spread here and that is less.
    fn hold(&mut self, app: &AppSay) {
        let aside = self.0.get_mut(&(app.project.clone(), app.environment));
        if let Some(aside) = aside.filter(|aside| !aside.booked) {
            aside.memory_mb = app.say.memory_mb.min(aside.memory_mb);
        }
    }

    /// The figure of the app `project`'s `environment`, where the server sets something aside for it.
    pub(super) fn of(&self, project: &ProjectId, environment: EnvTarget) -> Option<NonZeroU64> {
        self.0.get(&(project.clone(), environment)).and_then(|aside| NonZeroU64::new(aside.memory_mb))
    }
}

/// Whether the deploy with the say over `app` is live, by what its project has `routed`: production points at it, or it
/// is one of the previews.
fn is_live(app: &AppSay, routed: &[Routed]) -> bool {
    let Some(list) = routed.iter().find(|list| list.project == app.project) else { return false };
    match app.environment {
        EnvTarget::Production => list.production.as_ref() == Some(&app.say.deploy),
        EnvTarget::Preview => routed_as(EnvTarget::Preview, list.production.as_ref(), &list.ready)
            .iter()
            .any(|preview| preview.id == app.say.deploy),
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
        Some(project) => told_for(state, project, server, kind, runs_as).await,
        None => Ok(None),
    }
}

/// What `server` holds a job of `project` of this `kind` that `runs_as` these apps to: production's figure where that is
/// one of them and has one here, as `RoutingTable::memory_of` has it of the routes. A deploy that has the say is built
/// with its own figure, though it is not live yet. Who has the say is read first, then the spreads before the
/// placements, as for a table (`specs/tla/SpreadTable.tla`), and the moves after both. What is routed is read only where
/// a deploy has the say over one of these apps.
async fn told_for<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    server: &ServerId,
    kind: &JobKind,
    runs_as: &[EnvTarget],
) -> Result<Option<NonZeroU64>, Failure> {
    let of = std::slice::from_ref(&project.id);
    let mut says = state.servers.says_of(of).await.map_err(unavailable)?;
    says.retain(|app| runs_as.contains(&app.environment));
    let spreads = state.servers.spreads_of(of).await.map_err(unavailable)?;
    let placements = state.servers.placements_of(of).await.map_err(unavailable)?;
    let moving = state.servers.moving_in(&project.team).await.map_err(unavailable)?;
    let mut memory = Memory::on(server, &placements, &spreads, &moving);
    let deploys = |app: &&AppSay| kind.is_deploy() && &app.say.deploy == kind.revision();
    for app in says.iter().filter(deploys) {
        memory.hold(app);
    }
    if !says.iter().all(|app| deploys(&app)) {
        let routed = state.deployments.routed(of).await.map_err(unavailable)?;
        memory = memory.told(&says, &routed);
    }
    let production_first = [EnvTarget::Production, EnvTarget::Preview];
    Ok(production_first
        .into_iter()
        .filter(|app| runs_as.contains(app))
        .find_map(|app| memory.of(&project.id, app)))
}

#[cfg(test)]
#[path = "routing_memory_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "routing_told_tests.rs"]
mod told_tests;
