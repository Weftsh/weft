//! Placing apps on servers as their agents ask for work (PRD, "Servers and placement"; decision 0024).
//!
//! An app is a project's production, or its previews. When a server asks for work, an app with a build waiting
//! that is placed nowhere may be placed now, one for each ask: `weft_domain::place_new` picks the server with the
//! least to do, then the most free memory (decision 0247), and if that is the server asking, the placement is
//! recorded with a compare-and-set (`ServerStore::place`). The server then builds only apps placed on it, by whichever placement won, so two
//! servers that both read an app as unplaced never both build it (`specs/tla/Placement.tla`). Only the app's
//! team's servers are weighed (decision 0041): a server of another team never asks about this team's builds,
//! so choosing it would leave the app unbuilt for ever.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::moves::with_bookings;
use weft_domain::spreads::with_spreads;
use weft_domain::{
    AppSay, EnvTarget, Job, JobId, MemoryFigures, Move, Need, NoPlacement, Placement, Project, ProjectId,
    ProjectSlug, Revision, RevisionId, ServerCapacity, ServerId, ServerRecord, Spread, TeamId, Timestamp,
    Work, capacities, place_new,
};
use weft_ports::{Clock, MoveStore, ServerStore, ServerStoreError, SpreadStore};

use crate::prebuilds::projects_of;

/// An app: a project's production, or its previews.
pub type App = (ProjectId, EnvTarget);

/// The app a job builds: its project, and production or previews, as its deploy was made (decision 0065).
pub fn app_of(job: &Job) -> App {
    let (project, environment) = job.kind.app();
    (project.clone(), environment)
}

pub(crate) fn is_of(placement: &Placement, app: &App) -> bool {
    placement.project == app.0 && placement.environment == app.1
}

/// The one of `moving` that is booked to take the app from where it is `placed`.
pub(crate) fn booked_away<'a>(placed: &Placement, moving: &'a [Move]) -> Option<&'a Move> {
    moving.iter().find(|m| m.phase.holds_room() && m.of(placed) && m.from == placed.server)
}

/// The ids of a team's projects, for a store that needs no more of them.
pub(crate) fn ids_of(ours: &[Project]) -> Vec<ProjectId> {
    ours.iter().map(|project| project.id.clone()).collect()
}

/// What each of a team's projects says its apps get.
#[derive(Debug)]
pub(crate) struct Figures(BTreeMap<ProjectId, MemoryFigures>);

impl Figures {
    pub(crate) fn of(ours: &[Project]) -> Self {
        Self(ours.iter().map(|project| (project.id.clone(), project.memory)).collect())
    }

    /// What `project` says. One that is not among them says nothing of its own.
    pub(crate) fn said_by(&self, project: &ProjectId) -> MemoryFigures {
        self.0.get(project).copied().unwrap_or_default()
    }

    /// What `app` needs from a server.
    pub(crate) fn need(&self, app: &App) -> Need {
        Need::by_figures(app.1, &self.said_by(&app.0))
    }
}

/// The megabytes an app of `need` takes on the server `id`, one of `among`; `None` when it is not.
pub(crate) fn memory_there(need: &Need, id: &ServerId, among: &[ServerCapacity]) -> Option<u64> {
    among.iter().find(|server| &server.id == id).map(|server| need.memory_on(server))
}

/// Where the apps whose deploys wait are, as one server asks for work.
#[derive(Debug, Default)]
pub struct Placed {
    /// Those placed on it.
    pub here: BTreeSet<App>,
    /// Those placed on no server, the oldest deploy's first.
    pub nowhere: Vec<App>,
}

impl Placed {
    /// By `placements`, those of every project that one of `deploys` is of, as `server` asks.
    pub(crate) fn among(server: &ServerId, placements: &[Placement], deploys: &[&Job]) -> Self {
        let mut placed = Self::default();
        for app in deploys.iter().map(|job| app_of(job)) {
            match placements.iter().find(|p| is_of(p, &app)) {
                Some(on) if &on.server == server => {
                    placed.here.insert(app);
                }
                Some(_) => {}
                None if placed.nowhere.contains(&app) => {}
                None => placed.nowhere.push(app),
            }
        }
        placed
    }
}

/// Which of a team's servers are at work, as its jobs say (decision 0247). By default none is.
#[derive(Debug, Default)]
pub struct AtWork {
    /// The servers that hold a job's live lease.
    holding: BTreeSet<ServerId>,
    /// The apps a deploy of which waits for its prebuild.
    awaiting: BTreeSet<App>,
}

impl AtWork {
    /// By the team's jobs that wait and, read after them, those under a live lease, so that one handed out in between
    /// is among either. `held` are the deploys known to wait for a prebuild, one queued since among them.
    pub fn of(waiting: &[Job], leased: &[Job], held: &BTreeSet<JobId>, now: Timestamp) -> Self {
        let ahead: BTreeSet<&RevisionId> = waiting
            .iter()
            .chain(leased)
            .filter(|job| job.kind.is_ahead())
            .map(|job| job.kind.revision())
            .collect();
        let awaits = |job: &&Job| {
            job.kind.is_deploy() && (held.contains(&job.id) || ahead.contains(job.kind.revision()))
        };
        Self {
            holding: leased.iter().filter_map(|job| job.lease.holder(now)).cloned().collect(),
            awaiting: waiting.iter().filter(awaits).map(app_of).collect(),
        }
    }

    /// The same as `server` asks for work: it holds no job, whatever lease it left behind when it was started again.
    pub fn asked_by(mut self, server: &ServerId) -> Self {
        self.holding.remove(server);
        self
    }

    /// Whether `server` holds a job.
    pub(crate) fn holds(&self, server: &ServerId) -> bool {
        self.holding.contains(server)
    }

    pub(crate) fn of_server(&self, server: &ServerId, placements: &[Placement]) -> Work {
        if self.holds(server) {
            Work::HoldsJob
        } else if placements
            .iter()
            .any(|p| &p.server == server && self.awaiting.iter().any(|app| is_of(p, app)))
        {
            Work::AwaitsPrebuild
        } else {
            Work::Nothing
        }
    }
}

/// The room each of `records` has beside `placements`, what booked moves hold on it (decision 0071) and `spreads` (0178).
/// `asking` is the server that asks for work, if one does (`capacities`).
pub(crate) fn room_of(
    records: &[ServerRecord],
    placements: &[Placement],
    moving: &[Move],
    spreads: &[Spread],
    asking: Option<&ServerId>,
    now: Timestamp,
) -> Vec<ServerCapacity> {
    with_spreads(with_bookings(capacities(records, placements, asking, now), moving), spreads)
}

/// The megabytes a new app of `need` takes on `server` as that one asks for work, by the `room` there is then and who is
/// `at_work` (`AtWork::asked_by`). None when the app goes to another server first, or to none.
pub(crate) fn taken_by(
    server: &ServerId,
    need: &Need,
    room: &[ServerCapacity],
    placements: &[Placement],
    at_work: &AtWork,
) -> Option<u64> {
    let first = place_new(need, room, |id| at_work.of_server(id, placements)).ok()?;
    if &first == server { memory_there(need, server, room) } else { None }
}

/// Where a team's deploys go, as its servers, placements, spreads and moves were read.
#[derive(Debug)]
pub struct WhereTo {
    pub(crate) records: Vec<ServerRecord>,
    pub(crate) placements: Vec<Placement>,
    pub(crate) moving: Vec<Move>,
    pub(crate) spreads: Vec<Spread>,
    /// The room there is while no server asks for work.
    pub(crate) room: Vec<ServerCapacity>,
    pub(crate) figures: Figures,
    /// What the team's projects are called.
    pub(crate) names: BTreeMap<ProjectId, ProjectSlug>,
    /// Who has the say over the apps' memory, as far as it was read (`WhereTo::deciding`).
    pub(crate) says: Vec<AppSay>,
}

impl WhereTo {
    /// By all of a team's projects, `ours`, servers, placements, booked moves and spreads, as they were read at `now`.
    pub fn among(
        ours: &[Project],
        records: Vec<ServerRecord>,
        placements: Vec<Placement>,
        moving: Vec<Move>,
        spreads: &[Spread],
        now: Timestamp,
    ) -> Self {
        let room = room_of(&records, &placements, &moving, spreads, None, now);
        let names = ours.iter().map(|project| (project.id.clone(), project.name.clone())).collect();
        let (spreads, figures) = (spreads.to_vec(), Figures::of(ours));
        Self { records, placements, moving, spreads, room, figures, names, says: Vec::new() }
    }

    /// The server `app`'s next build goes to, or why it waits: the server it is placed on, or the one placement would
    /// choose now.
    pub fn server_for(&self, app: &App, at_work: &AtWork) -> Result<ServerId, NoPlacement> {
        if let Some(placed) = self.placed(app) {
            return Ok(placed.server.clone());
        }
        let doing = |id: &ServerId| at_work.of_server(id, &self.placements);
        place_new(&self.figures.need(app), &self.room, doing)
    }

    /// Why no server can take `deploy` now, as a dry run of it would say; none when one can, or its app has one, which
    /// may still have too little memory for it (`no_room_for`).
    pub fn nowhere_for(&self, deploy: &Revision) -> Option<NoPlacement> {
        self.server_for(&(deploy.project.clone(), deploy.environment), &AtWork::default()).err()
    }

    pub(crate) fn placed(&self, app: &App) -> Option<&Placement> {
        self.placements.iter().find(|placement| is_of(placement, app))
    }
}

#[derive(Debug)]
pub struct Placing<'a, S: ?Sized, C: ?Sized> {
    pub servers: &'a S,
    pub clock: &'a C,
}

impl<S: ServerStore + MoveStore + SpreadStore + ?Sized, C: Clock + ?Sized> Placing<'_, S, C> {
    /// Where `team`'s deploys go now, read once for all of them. `ours` are the team's projects, every one of them: no
    /// other's app is on its servers (decision 0041), so none is read. Reads only, so a dry run places nothing.
    pub async fn where_to(&self, team: &TeamId, ours: &[Project]) -> Result<WhereTo, ServerStoreError> {
        let ids = ids_of(ours);
        let spreads = self.servers.spreads_of(&ids).await?;
        let placements = self.servers.placements_of(&ids).await?;
        let records = self.servers.list(team).await?;
        let moving = self.servers.moving_in(team).await?;
        Ok(WhereTo::among(ours, records, placements, moving, &spreads, self.clock.now()))
    }

    /// The room each of `team`'s servers has beside `placements`, what booked moves hold on it and `spreads`.
    pub(crate) async fn room(
        &self,
        team: &TeamId,
        placements: &[Placement],
        spreads: &[Spread],
    ) -> Result<Vec<ServerCapacity>, ServerStoreError> {
        let records = self.servers.list(team).await?;
        let moving = self.servers.moving_in(team).await?;
        Ok(room_of(&records, placements, &moving, spreads, None, self.clock.now()))
    }

    /// Where the apps `deploys` build are, as `server` asks: placed on it, or nowhere yet, the oldest deploy's first. The
    /// placements of those apps' projects alone are read.
    pub async fn placed(&self, server: &ServerId, deploys: &[&Job]) -> Result<Placed, ServerStoreError> {
        let placements = self.servers.placements_of(&projects_of(deploys)).await?;
        Ok(Placed::among(server, &placements, deploys))
    }

    /// Places on `server`, one of `team`'s, the first of `apps` that goes to it before the team's other servers, and
    /// says which: one app at most, since it builds one at a time (`Placement.tla`'s `must-fail-all`). None when each
    /// goes elsewhere, or another server placed it first. `ours` are the team's projects, every one of them, as `where_to`
    /// takes them: the apps are theirs, and so is all that takes room on the team's servers.
    pub async fn place_one(
        &self,
        server: &ServerId,
        team: &TeamId,
        ours: &[Project],
        apps: &[App],
        at_work: &AtWork,
    ) -> Result<Option<App>, ServerStoreError> {
        let (now, figures, ids) = (self.clock.now(), Figures::of(ours), ids_of(ours));
        let spreads = self.servers.spreads_of(&ids).await?;
        let mut placements = self.servers.placements_of(&ids).await?;
        let records = self.servers.list(team).await?;
        let moving = self.servers.moving_in(team).await?;
        for app in apps {
            if placements.iter().any(|p| is_of(p, app)) {
                continue;
            }
            let need = figures.need(app);
            let room = room_of(&records, &placements, &moving, &spreads, Some(server), now);
            let Some(memory_mb) = taken_by(server, &need, &room, &placements, at_work) else { continue };
            let mine = Placement {
                project: app.0.clone(),
                environment: app.1,
                server: server.clone(),
                memory_mb,
                placed_at: now,
            };
            // The compare-and-set: whichever placement is there afterwards is the one that counts.
            // Nothing placed: the server stopped standing active, or its room was taken, since it was read.
            let Some(won) = self.servers.place(mine).await? else { continue };
            if &won.server == server {
                return Ok(Some(app.clone()));
            }
            placements.push(won);
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "placing_tests.rs"]
mod tests;
