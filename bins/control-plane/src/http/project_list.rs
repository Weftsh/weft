//! `projects.list`: every project of the team as `weft projects list` shows it. Where each stands, why its newest build
//! waits and the address its production is shown at are worked out from one read of all that says so (decision 0265), as
//! they are for a project by itself (`projects.get`, `deployments.list`).

use std::collections::BTreeMap;
use std::slice::from_ref;
use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::{Extension, Json};
use weft_adapter_postgres::ProjectList;
use weft_application::{Pinned, ProjectError, Queue, Reached, ShortApp, WhereTo, pinned_among, unrouted};
use weft_contracts::{ProjectView, StoppedView};
use weft_domain::{
    Caller, ProductionAlias, Project, ProjectId, Revision, RevisionId, RevisionStatus, TeamId, Timestamp,
};
use weft_ports::Clock;

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use super::waits_new_server::{Asked, new_server};
use crate::state::{AppState, Stores};

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let now = state.clock.now();
    let read = S::project_list(&state, &team, now).await.map_err(unavailable)?;
    let mut projects = read.projects.clone();
    // A client a person let read some projects is told of no other (decision 0241).
    if let Caller::Reader { reads, .. } = &caller {
        projects.retain(|project| reads.reaches(&project.id));
    }
    Ok(Json(views(&state, &read, &projects, &caller, now).await?))
}

/// `team`'s project called `name`, by itself.
pub(super) async fn one<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    name: &str,
    caller: &Caller,
) -> Result<ProjectView, Failure> {
    let now = state.clock.now();
    let read = S::project_list(state, team, now).await.map_err(unavailable)?;
    let project = named(state, team, &read, name).await?;
    let view = views(state, &read, from_ref(project), caller, now).await?.pop();
    view.ok_or_else(|| ProjectError::NotFound(name.to_owned()).into())
}

/// The project called `name` among those of `team` that were `read`. Where none is, it is asked for by itself, so that
/// it is refused as every other call refuses it, one whose row does not read back included.
pub(super) async fn named<'r, S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    read: &'r ProjectList,
    name: &str,
) -> Result<&'r Project, Failure> {
    if let Some(project) = read.projects.iter().find(|project| project.name.as_str() == name) {
        return Ok(project);
    }
    state.projects().get(team, name).await?;
    Err(ProjectError::NotFound(name.to_owned()).into())
}

/// The custom domain last known verified of each of `projects`, of those `read`, that has one.
pub(super) async fn last_known<S: Stores>(
    state: &AppState<S>,
    read: &ProjectList,
    projects: &[Project],
    now: Timestamp,
) -> BTreeMap<ProjectId, String> {
    super::canonical::last_known_among(state, projects, &read.domains, &reached(read), now).await
}

/// Each of `projects`, of those `read`, as `caller` is shown it.
async fn views<S: Stores>(
    state: &AppState<S>,
    read: &ProjectList,
    projects: &[Project],
    caller: &Caller,
    now: Timestamp,
) -> Result<Vec<ProjectView>, Failure> {
    let verified = last_known(state, read, projects, now).await;
    let stands = |id: &ProjectId| read.stands.iter().find(|stands| &stands.project == id);
    let down = |id: &ProjectId| read.takedowns.iter().find(|takedown| &takedown.project == id);
    let newest = projects.iter().filter_map(|project| stands(&project.id)?.newest.as_ref());
    let mut waits = waits(state, read, caller, newest, now).await?;
    // A project that never had a production has no alias: its first build is still to go live too.
    let none = ProductionAlias::default();
    let going = |project: &ProjectId| {
        let alias = read.aliases.get(project).unwrap_or(&none);
        stands(project).and_then(|s| s.newest.as_ref()).is_some_and(|newest| newest.going_live(alias, true))
    };
    let to = where_to(read, now);
    let view = |project: &Project| {
        let domain = verified.get(&project.id).map(String::as_str);
        let (stands, down) = (stands(&project.id).cloned(), down(&project.id));
        let mut view = super::projects::view(state, project, stands, &mut waits, down, domain);
        if let Some(newest) = &mut view.newest {
            newest.going_live = going(&project.id);
        }
        view.memory = Some(super::project_memory::view(&to, project));
        view.stopped = stopped(read, project, going(&project.id), now);
        view
    };
    Ok(projects.iter().map(view).collect())
}

/// That `project` is stopped, if it is. The deploy that is to start it is named while it is under way, or `going` live: one
/// that ended otherwise starts nothing, though the stop still has it.
fn stopped(read: &ProjectList, project: &Project, going: bool, now: Timestamp) -> Option<StoppedView> {
    let stop = project.stopped.as_ref()?;
    let newest =
        read.stands.iter().find(|stands| stands.project == project.id).and_then(|s| s.newest.as_ref());
    let ended = newest.filter(|newest| newest.status != RevisionStatus::Building && !going);
    let starts_with =
        stop.starts_with.as_ref().filter(|starts| ended.is_none_or(|ended| ended.id != **starts));
    Some(StoppedView::of(project.name.as_str(), stop, &read.servers, starts_with, now))
}

/// Where the team's productions are reached.
pub(super) fn reached(read: &ProjectList) -> Reached {
    let live = read.stands.iter().filter(|stands| stands.production.is_some());
    Reached::among(
        read.edge.as_ref(),
        read.placements.clone(),
        live.map(|stands| stands.project.clone()).collect(),
        read.servers.clone(),
        read.moving.clone(),
    )
}

/// Why each of `revisions`, the team's, waits, if it does: by the room and the jobs of every project of the team, told
/// in the names of those `caller` may see. Who has the say over an app's memory is read only where a deploy would else
/// be said to wait for more, and what becomes of the app, and how large a server is that Weft would add, only where one
/// of `revisions` does.
pub(super) async fn waits<'r, S: Stores>(
    state: &AppState<S>,
    read: &ProjectList,
    caller: &Caller,
    revisions: impl Iterator<Item = &'r Revision>,
    now: Timestamp,
) -> Result<BTreeMap<RevisionId, String>, Failure> {
    let revisions: Vec<&Revision> = revisions.collect();
    let (to, queue) = apps_and_jobs(read, now);
    let to = to.deciding(&queue, &*state.servers).await.map_err(unavailable)?;
    let short = to.short_apps_of(&queue, &revisions);
    let (mut memory, mut new) = (BTreeMap::new(), None);
    if let Some(project) = read.projects.first() {
        if !short.is_empty() || super::waits::any_new_app_for_memory(&to, &revisions) {
            new = new_server(state, &project.team, &to, Asked::ItsServers).await?;
        }
        let pinned = pinned(state, read, &short).await?;
        let going_by = (&pinned, &read.takedowns[..]);
        memory = super::waits_memory::said(state, &project.team, (&to, &short, new), going_by, now).await?;
    }
    Ok(super::waits::among((&to, &queue), (&memory, new), read.bucket, &read.projects, caller, revisions))
}

/// The domains that keep the productions of `short` on their servers.
async fn pinned<S: Stores>(
    state: &AppState<S>,
    read: &ProjectList,
    short: &[ShortApp],
) -> Result<Pinned, Failure> {
    let mut domains = Vec::new();
    for (project, _) in short.iter().map(ShortApp::app) {
        let its = S::domains_of(state, read, &project).await.map_err(unavailable)?;
        domains.extend(its.into_iter().map(|domain| (domain, project.clone())));
    }
    Ok(pinned_among(&domains, state.names_published.load(Ordering::Relaxed)))
}

/// Where the team's apps are and may go, by what was `read` at `now`.
fn where_to(read: &ProjectList, now: Timestamp) -> WhereTo {
    let ProjectList { projects, servers, placements, spreads, moving, .. } = read;
    WhereTo::among(projects, servers.clone(), placements.clone(), moving.clone(), spreads, now)
}

/// The same, and the team's jobs.
pub(super) fn apps_and_jobs(read: &ProjectList, now: Timestamp) -> (WhereTo, Queue) {
    let (ProjectList { moving, stands, .. }, to) = (read, where_to(read, now));
    let queue = Queue {
        waiting: read.waiting.clone(),
        leased: read.leased.clone(),
        prebuilds: read.prebuilds.clone(),
        building: read.building.clone(),
        unrouted: unrouted(moving, stands, &read.routed),
        now,
    };
    (to, queue)
}
