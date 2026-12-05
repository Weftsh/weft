//! `servers.drain` (decision 0071): the server takes no new apps, and its apps move to the team's other servers,
//! one at a time, as `Moving` books them.

use axum::extract::{Path, State};
use axum::{Extension, Json};
use weft_contracts::{DomainView, ErrorCode, MoveView, ServerDrained};
use weft_domain::{Caller, EnvTarget, Move, TeamId};
use weft_ports::{ProjectStore, ServerStore};

use super::Team;
use super::agent::unavailable;
use super::domains::view;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn drain<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<ServerDrained>, Failure> {
    let drained = state.moving(&team).drain(&id, &caller.named()).await?;
    let (moving, repoint) = match &drained.moving {
        Some(booked) => {
            let (moving, repoint) = described(&state, &team, booked).await?;
            (Some(moving), repoint)
        }
        None => (None, Vec::new()),
    };
    let apps = u64::try_from(drained.apps).unwrap_or(u64::MAX);
    Ok(Json(ServerDrained { id: drained.server.to_string(), apps, moving, repoint }))
}

/// The move `booked` as the wire shows it, and, for a production, its custom domains that reach it by address with
/// the records they need at the server it moves to.
async fn described<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    booked: &Move,
) -> Result<(MoveView, Vec<DomainView>), Failure> {
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let project = projects.into_iter().find(|p| p.id == booked.project).ok_or_else(|| {
        Failure::new(ErrorCode::Unavailable, format!("the move {} is of a project not found", booked.id))
    })?;
    let app = match booked.environment {
        EnvTarget::Production => project.name.to_string(),
        EnvTarget::Preview => format!("{} previews", project.name),
    };
    let moving = MoveView {
        id: booked.id.to_string(),
        app,
        from: booked.from.to_string(),
        to: booked.to.to_string(),
        phase: booked.phase.as_str().to_owned(),
    };
    if booked.environment != EnvTarget::Production {
        return Ok((moving, Vec::new()));
    }
    let domains = state.custom_domains().list(&project).await?;
    let servers = state.servers.list(team).await.map_err(unavailable)?;
    let to = servers.iter().find(|server| server.id == booked.to).and_then(|server| server.address);
    let repoint = state.domain_records().to_repoint(&project, domains, to).into_iter().map(view).collect();
    Ok((moving, repoint))
}

/// The custom domains `server` forwards on for productions that moved off it (decision 0071), each with the record
/// it needs at the server production runs on now: what removing `server` leaves a person to change by hand. Read
/// before it is removed, which ends the forwarding.
pub(super) async fn forwarded_by<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &str,
) -> Result<Vec<DomainView>, Failure> {
    let lingering = state.moving(team).lingering().await?;
    let forwards: Vec<_> = lingering.into_iter().filter(|l| l.from.as_str() == server).collect();
    if forwards.is_empty() {
        return Ok(Vec::new());
    }
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let servers = state.servers.list(team).await.map_err(unavailable)?;
    let records = state.domain_records();
    let mut repoint = Vec::new();
    for forward in forwards {
        let Some(project) = projects.iter().find(|p| p.id == forward.project) else { continue };
        let to = servers.iter().find(|s| s.id == forward.to).and_then(|s| s.address);
        repoint.extend(records.to_repoint(project, forward.domains, to).into_iter().map(view));
    }
    Ok(repoint)
}
