//! The pool as the autoscaler sees it (`weft_domain::autoscale`): each server with what its apps set aside, whether
//! Weft may remove it and whether its apps may move, built from what agents report and where apps are.

use std::collections::BTreeMap;

use weft_domain::moves::with_bookings;
use weft_domain::spreads::with_spreads;
use weft_domain::{
    BOOT_DEADLINE, CloudServer, Connection, EdgeRecord, EnvTarget, Job, Need, Placement, Pool, PoolServer,
    PoolState, ProjectId, ServerId, ServerLabel, ServerLoad, ServerRecord, Standing, Timestamp, capacities,
    place,
};

use crate::placing::app_of;
use crate::whereabouts::Whereabouts;

/// What waits for a server: the builds of apps placed nowhere yet, and the apps failed servers hold for want of a
/// server fit for them (decision 0177). Each counts only while no server of the pool has room for it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Waiting<'a> {
    pub jobs: &'a [Job],
    pub stranded: &'a [Placement],
}

/// The pool as the autoscaler sees it in a cloud account Weft may make `max_servers` in (none, for a team with no
/// cloud): online servers with what their apps set aside (and the room a booked move holds), and the servers Weft
/// made there that have not called in yet. Only those Weft made may be removed, and only they count against the
/// account's limit. An app moving off a server counts as one of its apps
/// until its move is over, and a pinned production that moved off it for as long as it forwards its domains, so
/// the server is not destroyed while it still forwards (decision 0071); a server running a pinned production keeps
/// its apps. A server the team's `edge` names, or whose address may lead visitors to it, is kept as well (decision
/// 0086). A spread holds its room and counts as
/// one of its server's apps until it is gone (decision 0178), and a server takes spreads where it takes productions and
/// its agent says it takes spreads. What each server is labelled for says which apps may move to it.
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
    let keeps = |server: &ServerId| {
        placements.iter().any(|p| {
            &p.server == server && p.environment == EnvTarget::Production && pinned.contains_key(&p.project)
        })
    };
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
            memory_total_mb: c.memory_total_mb,
            memory_reserved_mb: c.memory_reserved_mb,
            apps: u32::try_from(apps_on(&c.id, whereabouts)).unwrap_or(u32::MAX),
            takes_spreads: record.takes_spreads
                && record.labels.contains(&Need::for_environment(EnvTarget::Production).label),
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
        memory_total_mb: 0,
        memory_reserved_mb: 0,
        apps: 0,
        takes_spreads: false,
        labels: ServerLabel::every(),
        arch: None,
        load: ServerLoad::default(),
    }));
    let fixed = servers.iter().filter(|s| !s.removable).count();
    let gone_quiet = made.iter().filter(|m| !servers.iter().any(|s| s.id == m.id)).count();
    // `decide` compares the whole pool with the limit; the account's limit is on the servers Weft made.
    let limit = (max_servers as usize + fixed).saturating_sub(gone_quiet);
    let mut unplaceable: BTreeMap<(ProjectId, EnvTarget), u64> = BTreeMap::new();
    for app in waiting.jobs.iter().map(app_of) {
        let placed = placements.iter().any(|p| p.project == app.0 && p.environment == app.1);
        let need = Need::for_environment(app.1);
        if !placed && place(&need, &room).is_err() {
            unplaceable.insert(app, need.memory_mb);
        }
    }
    // A failed server is offline, so the room it has is no room: its apps count as builds placed nowhere do.
    for app in waiting.stranded {
        let need = Need { memory_mb: app.memory_mb, ..Need::for_environment(app.environment) };
        if place(&need, &room).is_err() {
            unplaceable.insert((app.project.clone(), app.environment), need.memory_mb);
        }
    }
    let waiting_mb = unplaceable.values().sum();
    let in_pool = |server: &ServerId| servers.iter().any(|s| &s.id == server);
    let spreads = spreads.iter().filter(|s| in_pool(&s.server)).cloned().collect();
    Pool { servers, waiting_mb, max_servers: u32::try_from(limit).unwrap_or(u32::MAX), spreads }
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
