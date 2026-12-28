//! The apps that run and have grown out of their servers, as the autoscaler counts them: the moves loop finds them
//! (`Moving::make_room`), and a look asks the rule again of each (`ShortOfMemory::new_server`) by the rows it has read
//! itself, since that list may be half a minute old.

use std::collections::BTreeSet;

use weft_domain::memory_moves::{NewServer, ShortOfMemory};
use weft_domain::{
    Arch, CloudServer, Connection, EnvTarget, Job, Move, MoveId, Need, Project, ServerId, ServerRecord,
    Standing, Timestamp,
};

use crate::moving_for_memory::{StillShort, move_for_memory};
use crate::placing::{App, WhereTo, app_of};
use crate::whereabouts::Whereabouts;

/// The apps a turn of the moves loop left short of memory.
#[derive(Debug, Clone, Copy)]
pub struct Grown<'a> {
    /// The one that waits longest first, as the loop books their moves.
    pub apps: &'a [StillShort],
    /// The kind of processor of a server that Weft would add.
    pub arch: Arch,
}

/// What the pool counts of them.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    /// The moves the loop has yet to book, as it will book them: each holds its room meanwhile.
    pub(crate) to_book: Vec<Move>,
    /// Those that have no server to go to, and would with one more.
    pub(crate) waiting: Vec<Waits>,
}

/// An app that has grown out of every server it could go to.
#[derive(Debug)]
pub(crate) struct Waits {
    pub(crate) environment: EnvTarget,
    /// Its whole new figure, since it moves as a whole.
    pub(crate) memory_mb: u64,
    /// Whether a new server helps it, if that has the room.
    pub(crate) by_a_new_one: bool,
    /// The one being drained that Weft may keep, where it would go then.
    pub(crate) by_keeping: Option<ServerId>,
}

/// Whether `record` is being drained and is one of `made`, so that Weft may keep it after all, as `decide` does with
/// `Undrain`.
pub(crate) fn may_be_kept(record: &ServerRecord, made: &[CloudServer]) -> bool {
    record.standing == Standing::Draining && made.iter().any(|m| m.id == record.id)
}

/// The apps of `projects` whose next deploy would find too little memory on the server they run on (decision 1846), as the
/// loop finds them: none on a server whose agent takes no figures.
pub(crate) fn short_where_they_run(
    projects: &[Project],
    records: &[ServerRecord],
    whereabouts: &Whereabouts,
    now: Timestamp,
) -> BTreeSet<App> {
    let Whereabouts { placements, moving, spreads, .. } = whereabouts;
    let apps = placements.iter().map(|placed| (placed.project.clone(), placed.environment));
    let to = WhereTo::among(projects, records.to_vec(), placements.clone(), moving.clone(), spreads, now);
    apps.filter(|app| to.no_room(app, now, None).is_some()).collect()
}

/// Those of them with a deploy among `jobs`, which waits for that memory.
pub(crate) fn wait_for_memory(
    (jobs, projects): (&[Job], &[Project]),
    records: &[ServerRecord],
    whereabouts: &Whereabouts,
    now: Timestamp,
) -> BTreeSet<App> {
    let mut deployed: BTreeSet<App> = jobs.iter().filter(|job| job.kind.is_deploy()).map(app_of).collect();
    if !deployed.is_empty() {
        let short = short_where_they_run(projects, records, whereabouts, now);
        deployed.retain(|app| short.contains(app));
    }
    deployed
}

impl Grown<'_> {
    /// Those that still wait: the app is where the list has it, on a server that calls in, and one of `jobs` is a deploy of
    /// it that finds too little memory there.
    pub(crate) fn counted(
        &self,
        (jobs, projects): (&[Job], &[Project]),
        (records, made): (&[ServerRecord], &[CloudServer]),
        whereabouts: &Whereabouts,
        now: Timestamp,
    ) -> Counted {
        let mut counted = Counted::default();
        // Only ever compared by its app and servers, never stored.
        let Ok(id) = MoveId::parse("mov_to_book") else { return counted };
        if self.apps.is_empty() {
            return counted;
        }
        let Whereabouts { placements, moving, pinned, spreads, .. } = whereabouts;
        let to = WhereTo::among(projects, records.to_vec(), placements.clone(), moving.clone(), spreads, now);
        // With those it finds here: a server takes part in one move at a time, for the loop as well.
        let mut moves = moving.clone();
        for StillShort { placed: listed, cancelled } in self.apps {
            let app = (listed.project.clone(), listed.environment);
            let Some(placed) = to.placed(&app).filter(|placed| placed.server == listed.server) else {
                continue;
            };
            let calls_in =
                |r: &&ServerRecord| r.id == placed.server && r.connection(now) == Connection::Online;
            let Some(home) = records.iter().find(calls_in) else { continue };
            // The oldest first, so the last is the newest, which the loop goes by.
            let deploy = jobs.iter().rfind(|job| job.kind.is_deploy() && app_of(job) == app);
            if deploy.and_then(|job| to.no_room(&app, job.created_at, None)).is_none() {
                continue;
            }
            let figures = to.figures.said_by(&app.0);
            let rule = ShortOfMemory {
                app: placed,
                team: &home.team,
                figures: &figures,
                // The loop hands on no app of a project that is.
                taken_down: false,
                pinned_by: pinned.get(&app.0).map_or(&[], Vec::as_slice),
                only_build_here: Some(whereabouts.only_here(&app.0, app.1)),
                servers: records,
                placements,
                moves: &moves,
                spreads,
                cancelled,
                now,
            };
            let memory_mb = Need::by_figures(app.1, &figures).memory_mb;
            let by_a_new_one = match rule.new_server(self.arch) {
                NewServer::HasOne(server) => {
                    let booked = move_for_memory(id.clone(), &home.team, placed, (server, memory_mb), now);
                    moves.push(booked.clone());
                    counted.to_book.push(booked);
                    continue;
                }
                NewServer::Helps => true,
                NewServer::NoHelp => false,
            };
            // The same rule, were those that may be kept active again. Not its own, which the drain takes it off.
            let kept: Vec<ServerRecord> = records
                .iter()
                .map(|r| match r.id != placed.server && may_be_kept(r, made) {
                    true => ServerRecord { standing: Standing::Active, ..r.clone() },
                    false => r.clone(),
                })
                .collect();
            let by_keeping = match (ShortOfMemory { servers: &kept, ..rule }).new_server(self.arch) {
                NewServer::HasOne(server) => Some(server),
                NewServer::Helps | NewServer::NoHelp => None,
            };
            if by_a_new_one || by_keeping.is_some() {
                counted.waiting.push(Waits { environment: app.1, memory_mb, by_a_new_one, by_keeping });
            }
        }
        counted
    }
}
