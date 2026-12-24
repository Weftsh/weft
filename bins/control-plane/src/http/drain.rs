//! `servers.drain` (decision 0071): the server takes no new apps, and its apps move to the team's other servers,
//! one at a time, as `Moving` books them; and `servers.undrain`, which stops that.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use weft_contracts::{DomainView, MoveView, ServerDrained, ServerUndrained};
use weft_domain::{Caller, EnvTarget, Move, Placement, Project, ProjectId, ServerId, ServerRecord, TeamId};
use weft_ports::{ProjectStore, ServerStore};

use super::Team;
use super::agent::unavailable;
use super::domains::view;
use super::failure::Failure;
use super::server_list::move_view;
use crate::state::{AppState, Stores};

pub(super) async fn drain<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<ServerDrained>, Failure> {
    // Asked by a person: a connection that cannot be read is said, not taken for none.
    let bucket = state.storage(&team).connection().await?.is_some();
    let drained = state.moving(&team).drain(&id, &caller.named(), &state.builds_kept(Some(bucket))).await?;
    let (apps, moving, repoint) = match &drained.moving {
        Some(booked) => match described(&state, &team, booked).await? {
            Some((moving, repoint)) => (drained.apps, Some(moving), repoint),
            // It went with its project.
            None => (drained.apps.saturating_sub(1), None, Vec::new()),
        },
        None => (drained.apps, None, Vec::new()),
    };
    let apps = u64::try_from(apps).unwrap_or(u64::MAX);
    Ok(Json(ServerDrained { id: drained.server.to_string(), apps, moving, repoint }))
}

/// `servers.undrain`: a person stops a drain. The server takes apps again; the move under way off it goes on.
pub(super) async fn undrain<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<ServerUndrained>, Failure> {
    let undrained = state.moving(&team).undrain(&id, &caller.named()).await?;
    let moving = match &undrained.moving {
        Some(moving) => described(&state, &team, moving).await?.map(|(moving, _)| moving),
        None => None,
    };
    let id = undrained.server.to_string();
    Ok(Json(ServerUndrained { id, was_draining: undrained.was_draining, moving }))
}

/// The move `booked` as the wire shows it, and, for a production, its custom domains that reach it by address with
/// the records they need at the server it moves to. None when its project was deleted since the move was read.
async fn described<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    booked: &Move,
) -> Result<Option<(MoveView, Vec<DomainView>)>, Failure> {
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let Some(moving) = move_view(&projects, booked) else { return Ok(None) };
    let Some(project) = projects.into_iter().find(|p| p.id == booked.project) else { return Ok(None) };
    if booked.environment != EnvTarget::Production {
        return Ok(Some((moving, Vec::new())));
    }
    let domains = state.custom_domains().list(&project).await?;
    let servers = state.servers.list(team).await.map_err(unavailable)?;
    let to = servers.iter().find(|server| server.id == booked.to).and_then(|server| server.address);
    let repoint = state.domain_records().to_repoint(&project, domains, to).into_iter().map(view).collect();
    Ok(Some((moving, repoint)))
}

/// The custom domains `server` forwards on for productions that moved off it (decision 0071), each with the record
/// it needs at the server production runs on now: what removing `server` leaves a person to change by hand. Read
/// before it is removed, which ends the forwarding.
pub(super) async fn forwarded_by<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &str,
) -> Result<Vec<DomainView>, Failure> {
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let servers = state.servers.list(team).await.map_err(unavailable)?;
    let ids: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).collect();
    let placements = state.servers.placements_of(&ids).await.map_err(unavailable)?;
    let forwarded = forwarded(state, team, &projects, &servers, &placements).await?;
    Ok(forwarded
        .into_iter()
        .find(|(id, _)| id.as_str() == server)
        .map(|(_, domains)| domains)
        .unwrap_or_default())
}

/// The custom domains each of the team's servers forwards on for productions that moved off it, each with the
/// record it needs at the server production runs on now. Given the team's projects, its servers and where its apps are
/// placed, which it does not read again.
pub(super) async fn forwarded<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    projects: &[Project],
    servers: &[ServerRecord],
    placements: &[Placement],
) -> Result<BTreeMap<ServerId, Vec<DomainView>>, Failure> {
    let lingering = state.moving(team).lingering(projects, servers, placements).await?;
    let mut forwarded: BTreeMap<ServerId, Vec<DomainView>> = BTreeMap::new();
    let records = state.domain_records();
    for forward in lingering {
        let Some(project) = projects.iter().find(|p| p.id == forward.project) else { continue };
        let to = servers.iter().find(|s| s.id == forward.to).and_then(|s| s.address);
        let views = records.to_repoint(project, forward.domains, to).into_iter().map(view);
        forwarded.entry(forward.from).or_default().extend(views);
    }
    Ok(forwarded)
}
