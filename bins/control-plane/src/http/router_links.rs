//! `logs.whole` (decision 0085) and `metrics.full` (decision 0099): a link to each of the team's servers that serves
//! one of the project's apps itself, on a host it serves (production's first), with a grant for that host good for
//! five minutes, signed with the key its routers check share links with. What a server keeps goes from its router to
//! whoever asked, never through here.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, State};
use weft_application::ProjectError;
use weft_contracts::{
    HostRoute, Kept, METRICS_PATH, RouteEnvironment, RouterGrant, RouterLink, RouterLinks, WHOLE_LOG_PATH,
};
use weft_domain::{ProjectSlug, TeamId};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_project::{ProjectReading, routed_of};
use super::{Team, project_list};
use crate::state::{AppState, Stores};

/// `logs.whole`: each server's link to the project's whole log.
pub(super) async fn whole_log<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<RouterLinks>, Failure> {
    links(&state, &team, &name, Kept::Logs).await.map(Json)
}

/// `metrics.full`: each server's link to the project's full metrics.
pub(super) async fn full_metrics<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<RouterLinks>, Failure> {
    links(&state, &team, &name, Kept::Metrics).await.map(Json)
}

async fn links<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    name: &str,
    kept: Kept,
) -> Result<RouterLinks, Failure> {
    let path = match kept {
        Kept::Logs => WHOLE_LOG_PATH,
        Kept::Metrics => METRICS_PATH,
    };
    let now = state.clock.now();
    let slug = ProjectSlug::parse(name).map_err(|_| ProjectError::NotFound(name.to_owned()))?;
    // Neither waits for the other.
    let (listed, routed) = tokio::join!(S::project_list(state, team, now), routed_of(state, team, &slug));
    let listed = listed.map_err(unavailable)?;
    let project = project_list::named(state, team, &listed, name).await?;
    // Once for all the servers: a reading for each would cost its trips to the database again.
    let read = ProjectReading::of(state, &listed, project, routed?).await?;
    let id = project.id.to_string();
    let (mut links, mut hosts) = (Vec::new(), BTreeSet::new());
    for server in &listed.servers {
        // A host routed by more than one server (an app placed nowhere yet) reaches one of them by its name.
        let host = host_on(&read.routes_on(&server.id)).filter(|host| hosts.insert(host.clone()));
        let Some(host) = host else { continue };
        let grant = RouterGrant::new(kept, &id, &host, now);
        let token = grant.encode(|json| state.signer.sign(json));
        let url = format!("https://{host}{path}?grant={token}");
        links.push(RouterLink { server: server.id.to_string(), url, expires_at: grant.expires_at });
    }
    Ok(RouterLinks { links })
}

/// The host a server with `routes`, one project's, answers what it keeps of the project on: one whose app it serves itself
/// (not one it is moving away, or on), production's own name before its custom domains and previews.
fn host_on(routes: &[HostRoute]) -> Option<String> {
    let served = routes
        .iter()
        .filter(|route| route.moving.as_ref().is_none_or(weft_contracts::RouteMove::serves_here));
    served
        .min_by_key(|route| route.environment != RouteEnvironment::Production)
        .map(|route| route.host.clone())
}
