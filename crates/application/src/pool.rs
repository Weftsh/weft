//! The pool as the autoscaler sees it (`weft_domain::autoscale`): each server with what is set aside on it, whether
//! Weft may remove it and whether its apps may move, built from what agents report and where apps are.

use std::collections::BTreeSet;

use weft_domain::failover::lands;
use weft_domain::moves::with_bookings;
use weft_domain::spreads::with_spreads;
use weft_domain::{
    BOOT_DEADLINE, CloudServer, Connection, EdgeRecord, EnvTarget, Job, Need, Placement, Pool, PoolLimit,
    PoolServer, PoolState, Project, ProjectId, ServerCapacity, ServerId, ServerLabel, ServerLoad,
    ServerRecord, Standing, Timestamp, capacities, place,
};

use crate::new_server::memory_on_new;
use crate::placing::{App, app_of, memory_there};
use crate::pool_grown::{Counted, Grown, Waits, may_be_kept, wait_for_memory};
use crate::whereabouts::Whereabouts;

/// What waits for a server: the builds of apps placed nowhere yet, the apps failed servers hold for want of a
/// server fit for them (decision 0177), and those that have `grown` out of every server and move once there is one
/// (decision 0257). They count together: only those the pool has no room for beside the others.
/// `jobs` are oldest first, as the queue lists them, and `projects` the team's, whose memory figures their apps go by.
/// One that a server Weft would make could not hold waits for none (decision 1678), unless one that Weft is draining could:
/// `new_server_mb` is what a new server has, `None` where that is not known, and every app counts.
#[derive(Debug, Clone, Copy, Default)]
pub struct Waiting<'a> {
    pub jobs: &'a [Job],
    pub projects: &'a [Project],
    pub stranded: &'a [Placement],
    pub grown: Option<Grown<'a>>,
    pub new_server_mb: Option<u64>,
}

/// The pool as the autoscaler sees it in a cloud account Weft may make `max_servers` in (none, for a team with no
/// cloud): online servers with what their apps and services set aside (and the room a booked move holds), and the servers Weft
/// made there that have not called in yet. Only those Weft made may be removed, and only they count against the
/// account's limit. An app moving off a server counts as one of its apps
/// until its move is over, and a pinned production that moved off it for as long as it forwards its domains, so
/// the server is not destroyed while it still forwards (decision 0071); a server running a pinned production, or
/// an app with its only build there, keeps its apps. A server the team's `edge` names, or whose address may lead
/// visitors to it, is kept as well (decision 0086). A spread holds its room and counts as
/// one of its server's apps until it is gone (decision 0178), and a server takes spreads where it takes productions and
/// its agent says it takes spreads. What each server is labelled for says which apps may move to it. An app that has grown
/// out of its server and has another to go to holds its room there as if its move were booked, and that server is not
/// drained before it is. Nor is one with an app whose newest deploy waits for memory there (decision 1846), nor one with a
/// marketplace service: one there always holds memory, which the server's record says.
pub fn pool_of(
    max_servers: u32,
    made: &[CloudServer],
    records: &[ServerRecord],
    whereabouts: &Whereabouts,
    edge: Option<&EdgeRecord>,
    waiting: Waiting<'_>,
    now: Timestamp,
) -> Pool {
    let Whereabouts { placements, moving, pinned, spreads, .. } = whereabouts;
    let grown =
        waiting.grown.map(|g| g.counted((waiting.jobs, waiting.projects), (records, made), whereabouts, now));
    let Counted { to_book, waiting: grown } = grown.unwrap_or_default();
    let wait_for_memory = wait_for_memory((waiting.jobs, waiting.projects), records, whereabouts, now);
    let keeps = |server: &ServerId| {
        let holds = placements.iter().any(|p| {
            let is_pinned = p.environment == EnvTarget::Production && pinned.contains_key(&p.project);
            let waits = || wait_for_memory.contains(&(p.project.clone(), p.environment));
            &p.server == server && (is_pinned || whereabouts.only_here(&p.project, p.environment) || waits())
        });
        holds || to_book.iter().any(|m| &m.to == server)
    };
    let moving = &[moving.as_slice(), to_book.as_slice()].concat();
    let online: Vec<ServerRecord> = records
        .iter()
        .filter(|r| r.connection(now) == Connection::Online && r.standing != Standing::Retired)
        .cloned()
        .collect();
    let room = with_spreads(with_bookings(capacities(&online, placements, None, now), moving), spreads);
    let mut servers: Vec<PoolServer> = room
        .iter()
        .zip(&online)
        .map(|(c, record)| PoolServer {
            id: c.id.clone(),
            state: if record.standing == Standing::Draining {
                PoolState::Draining
            } else {
                PoolState::Active
            },
            removable: made.iter().any(|m| m.id == c.id),
            movable: !keeps(&c.id),
            edge: edge.is_some_and(|e| e.keeps(&c.id, now)),
            has_services: record.services_mb > 0,
            memory_total_mb: c.memory_total_mb,
            memory_reserved_mb: c.memory_reserved_mb,
            apps: u32::try_from(apps_on(&c.id, whereabouts)).unwrap_or(u32::MAX),
            takes_spreads: record.takes_spreads
                && record.labels.contains(&Need::for_environment(EnvTarget::Production).label),
            takes_memory: c.takes_memory,
            labels: c.labels.clone(),
            arch: record.arch,
            load: ServerLoad::default(),
        })
        .collect();
    // One past its boot deadline is on its way no more, and what it would hold is not waited for: it takes its place under
    // the account's limit, below, until it is gone.
    let on_its_way =
        |m: &&CloudServer| !records.iter().any(|r| r.id == m.id) && now.since(m.created_at) < BOOT_DEADLINE;
    servers.extend(made.iter().filter(on_its_way).map(|m| PoolServer {
        id: m.id.clone(),
        state: PoolState::Provisioning,
        removable: true,
        movable: true,
        edge: false,
        has_services: false,
        memory_total_mb: 0,
        memory_reserved_mb: 0,
        apps: 0,
        takes_spreads: false,
        takes_memory: false,
        labels: ServerLabel::every(),
        arch: None,
        load: ServerLoad::default(),
    }));
    let fixed = servers.iter().filter(|s| !s.removable).count();
    let gone_quiet = made.iter().filter(|m| !servers.iter().any(|s| s.id == m.id)).count();
    let limit = PoolLimit::of(max_servers, fixed, gone_quiet);
    let kept = room.iter().zip(&online).filter(|(_, record)| may_be_kept(record, made));
    // `capacities` has a draining server offline, which takes nothing. Were it kept, it would take what it has room for.
    let kept = kept.map(|(c, _)| ServerCapacity { online: true, ..c.clone() }).collect();
    let (waiting_mb, waited_for) = left_over(waiting, &grown, placements, room, kept);
    let in_pool = |server: &ServerId| servers.iter().any(|s| &s.id == server);
    let spreads = spreads.iter().filter(|s| in_pool(&s.server)).cloned().collect();
    // Only the team's: `moving` has every team's moves.
    let ours = |server: &ServerId| records.iter().any(|r| &r.id == server);
    let under_way = moving.iter().filter(|m| m.phase.under_way() && ours(&m.from)).map(|m| m.cause).collect();
    Pool { servers, waiting_mb, waited_for, limit, spreads, under_way, wait_for_memory }
}

/// The memory of the waiting apps that find no room in `room`, each that fits taking its memory where placement would put
/// it. The apps of failed servers come first, since visitors wait for them, then new apps, the oldest deploy first. Where
/// there is no room, either counts with what it would take on a server Weft makes, whose agent takes figures (decision
/// 0257). Where it would not fit there either (`memory_on_new`), it counts with what it would take on one of `kept`, those
/// being drained that Weft may keep, beside the others that count for that, and not at all where none has room. An app
/// counts once, and not at all where it has a server that is not the failed one. Those of `grown` found no room already, and
/// count in the same way with their whole figure. With it, those of `kept` that an app counts for.
fn left_over(
    waiting: Waiting<'_>,
    grown: &[Waits],
    placements: &[Placement],
    mut room: Vec<ServerCapacity>,
    mut kept: Vec<ServerCapacity>,
) -> (u64, BTreeSet<ServerId>) {
    let server_of = |(project, environment): &App| {
        placements.iter().find(|p| &p.project == project && &p.environment == environment).map(|p| &p.server)
    };
    let stranded = waiting.stranded.iter().filter_map(|placed| {
        let app = (placed.project.clone(), placed.environment);
        // What a failover pass left may have a server by now, where its memory is set aside already.
        let stays = server_of(&app).is_none_or(|server| server == &placed.server);
        stays.then_some((app, placed.memory_mb, None))
    });
    let figures_of = |id: &ProjectId| waiting.projects.iter().find(|p| &p.id == id).map(|p| p.memory);
    let new = waiting.jobs.iter().map(app_of).filter(|app| server_of(app).is_none());
    let new = new.map(|app| {
        let need = Need::by_figures(app.1, &figures_of(&app.0).unwrap_or_default());
        (app, need.memory_mb, Some(need))
    });
    let mut left_over = 0_u64;
    let mut waited_for = BTreeSet::new();
    let mut on_kept = |(server, memory_mb): (ServerId, u64)| {
        waited_for.insert(server);
        memory_mb
    };
    for app in grown {
        let on_new = memory_on_new(app.environment, app.memory_mb, false, waiting.new_server_mb);
        let waits = on_new.filter(|_| app.by_a_new_one).or_else(|| {
            let server = kept.iter_mut().find(|c| Some(&c.id) == app.by_keeping.as_ref());
            let server = server.filter(|c| c.free_mb() >= app.memory_mb)?;
            Some(on_kept(set_aside(app.memory_mb, server)))
        });
        left_over = left_over.saturating_add(waits.unwrap_or(0));
    }
    let mut counted = BTreeSet::new();
    for (app, memory_mb, new) in stranded.chain(new) {
        if !counted.insert(app.clone()) || takes_room(app.1, memory_mb, new.as_ref(), &mut room).is_some() {
            continue;
        }
        let waits = memory_on_new(app.1, memory_mb, new.is_none(), waiting.new_server_mb)
            .or_else(|| takes_room(app.1, memory_mb, new.as_ref(), &mut kept).map(&mut on_kept));
        left_over = left_over.saturating_add(waits.unwrap_or(0));
    }
    (left_over, waited_for)
}

/// The server among `room` an app goes to and the megabytes it takes, set aside there: a `new` one what it needs on that
/// server (`Need`), one of a failed server no more than there is room for, as the failover gives it (`lands`). `None` where
/// none has room.
fn takes_room(
    environment: EnvTarget,
    memory_mb: u64,
    new: Option<&Need>,
    room: &mut [ServerCapacity],
) -> Option<(ServerId, u64)> {
    let (id, mb) = match new {
        None => lands(environment, memory_mb, room).ok()?,
        Some(need) => {
            let id = place(need, room).ok()?;
            let mb = memory_there(need, &id, room)?;
            (id, mb)
        }
    };
    Some(set_aside(mb, room.iter_mut().find(|c| c.id == id)?))
}

/// `server` and `memory_mb`, once they are set aside on it.
fn set_aside(memory_mb: u64, server: &mut ServerCapacity) -> (ServerId, u64) {
    server.memory_reserved_mb = server.memory_reserved_mb.saturating_add(memory_mb);
    (server.id.clone(), memory_mb)
}

/// The apps placed on `server`, with those moving off it whose move is not over, those it still forwards for, and the
/// spreads it runs.
fn apps_on(server: &ServerId, whereabouts: &Whereabouts) -> usize {
    let Whereabouts { placements, moving, lingering, spreads, .. } = whereabouts;
    let placed = placements.iter().filter(|p| &p.server == server).count();
    let leaving = moving.iter().filter(|m| m.phase.in_flight() && &m.from == server);
    let leaving = leaving.filter(|m| !placements.iter().any(|p| m.of(p) && &p.server == server)).count();
    let spread = spreads.iter().filter(|s| &s.server == server && s.phase.runs()).count();
    placed + leaving + lingering.iter().filter(|l| &l.from == server).count() + spread
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
