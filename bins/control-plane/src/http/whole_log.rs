//! `logs.whole` (decision 0085): a link to each of the team's servers that serves one of the project's apps itself,
//! on a host it serves (production's first), with a grant for that host good for five minutes, signed with the key
//! its routers check share links with. The lines go from each server's router to whoever asked, never through here.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, State};
use weft_contracts::{LogGrant, RouteEnvironment, RoutingTable, WHOLE_LOG_PATH, WholeLogLink, WholeLogLinks};
use weft_ports::ServerStore;

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use super::routing_table::table_for;
use crate::state::{AppState, Stores};

pub(super) async fn links<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<WholeLogLinks>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let id = project.id.to_string();
    let now = state.clock.now();
    let (mut links, mut hosts) = (Vec::new(), BTreeSet::new());
    for server in state.servers.list(&team).await.map_err(unavailable)? {
        let table = table_for(&state, &team, Some(&server.id)).await?;
        // A host routed by more than one server (an app placed nowhere yet) reaches one of them by its name.
        let Some(host) = host_on(&table, &id).filter(|host| hosts.insert(host.clone())) else { continue };
        let grant = LogGrant::new(&id, &host, now);
        let token = grant.encode(|json| state.signer.sign(json));
        let url = format!("https://{host}{WHOLE_LOG_PATH}?grant={token}");
        links.push(WholeLogLink { server: server.id.to_string(), url, expires_at: grant.expires_at });
    }
    Ok(Json(WholeLogLinks { links }))
}

/// The host a server with `table` answers `project`'s whole log on: one whose app it serves itself (not one it is
/// moving away, or on), production's own name before its custom domains and previews.
fn host_on(table: &RoutingTable, project: &str) -> Option<String> {
    let served = table.routes.iter().filter(|route| {
        route.project == project && route.moving.as_ref().is_none_or(weft_contracts::RouteMove::serves_here)
    });
    served
        .min_by_key(|route| route.environment != RouteEnvironment::Production)
        .map(|route| route.host.clone())
}
