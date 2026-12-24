//! `projects.list`: every project of the team as `weft projects list` shows it. Where each stands, why its newest build
//! waits and the address its production is shown at are worked out from one read of all that says so (decision 0265).

use std::collections::BTreeMap;

use axum::extract::State;
use axum::{Extension, Json};
use weft_adapter_postgres::ProjectList;
use weft_application::{Queue, Reached, WhereTo, unrouted};
use weft_contracts::ProjectView;
use weft_domain::{Caller, ProjectId, RevisionId, Timestamp};
use weft_ports::Clock;

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let now = state.clock.now();
    let read = S::project_list(&state, &team, now).await.map_err(unavailable)?;
    let reached = reached(&read);
    let ProjectList { domains, takedowns, .. } = &read;
    let mut projects = read.projects.clone();
    // A client a person let read some projects is told of no other (decision 0241).
    if let Caller::Reader { reads, .. } = &caller {
        projects.retain(|project| reads.reaches(&project.id));
    }
    let verified = super::canonical::last_known_among(&state, &projects, domains, &reached, now).await;
    let down = |project: &ProjectId| takedowns.iter().find(|takedown| &takedown.project == project);
    let mut waits = waits(&read, &caller, now);
    let views = projects.iter().map(|project| {
        let stands = read.stands.iter().find(|stands| stands.project == project.id).cloned();
        let domain = verified.get(&project.id).map(String::as_str);
        super::projects::view(&state, project, stands, &mut waits, down(&project.id), domain)
    });
    Ok(Json(views.collect()))
}

/// Where the team's productions are reached.
fn reached(read: &ProjectList) -> Reached {
    let live = read.stands.iter().filter(|stands| stands.production.is_some());
    Reached::among(
        read.edge.as_ref(),
        read.placements.clone(),
        live.map(|stands| stands.project.clone()).collect(),
        read.servers.clone(),
        read.moving.clone(),
    )
}

/// Why the newest deployment of each project waits, if it does: by the room and the jobs of every project of the team,
/// told in the names of those `caller` may see.
fn waits(read: &ProjectList, caller: &Caller, now: Timestamp) -> BTreeMap<RevisionId, String> {
    let ProjectList { servers, placements, spreads, moving, stands, .. } = read;
    let to = WhereTo::among(servers.clone(), placements.clone(), moving.clone(), spreads, now);
    let queue = Queue {
        waiting: read.waiting.clone(),
        leased: read.leased.clone(),
        prebuilds: read.prebuilds.clone(),
        building: read.building.clone(),
        unrouted: unrouted(moving, stands, &read.routed),
        now,
    };
    let newest = stands.iter().filter_map(|stands| stands.newest.as_ref());
    super::waits::among(&to, &queue, read.bucket, &read.projects, caller, newest)
}
