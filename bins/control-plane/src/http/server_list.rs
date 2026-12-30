//! `servers.list`: every server of the team as `weft servers list` shows it. Its state, where it is, the apps placed
//! on it and the memory they set aside (with what its services and a move booked onto it hold), the moves under way onto it or
//! off it, and the custom domains it still forwards after a production moved off it (decision 0071); how many of its
//! apps run or sleep, and how many more fit (decision 0097); and each production it runs as a spread from its home,
//! with the room it holds (decision 0178).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use weft_adapter_postgres::ServerList;
use weft_application::{lingering_by, pinned_among};
use weft_contracts::{DomainView, MoveView, RoomView, ServerView};
use weft_domain::{
    CloudServer, Connection, EnvTarget, Move, Project, Room, ServerId, ServerRecord, ShownConnection,
    SpreadPhase, Standing, TeamId,
};
use weft_ports::Clock;

use super::Team;
use super::agent::unavailable;
use super::drain::forwarded;
use super::failure::Failure;
use super::servers::{add_key, install_command};
use crate::state::{AppState, Stores};

/// An app as a person names it: `shop`, or `shop previews`.
pub(super) fn app_name(project: &Project, environment: EnvTarget) -> String {
    match environment {
        EnvTarget::Production => project.name.to_string(),
        EnvTarget::Preview => format!("{} previews", project.name),
    }
}

/// A production running its web processes on a server besides its home (decision 0178): `shop (spread from srv_1)`,
/// with `starting` or `leaving` while its names do not point at it.
fn spread_name(project: &Project, home: &ServerId, phase: SpreadPhase) -> String {
    match phase {
        SpreadPhase::Serving => format!("{} (spread from {home})", project.name),
        _ => format!("{} (spread from {home}, {})", project.name, phase.as_str()),
    }
}

/// `moved` as the wire shows it; none when its project is not among `projects`.
pub(super) fn move_view(projects: &[Project], moved: &Move) -> Option<MoveView> {
    let project = projects.iter().find(|p| p.id == moved.project)?;
    Some(MoveView {
        id: moved.id.to_string(),
        app: app_name(project, moved.environment),
        from: moved.from.to_string(),
        to: moved.to.to_string(),
        phase: moved.phase.as_str().to_owned(),
    })
}

/// What a server holds: the apps placed on it, the memory they, its services and any move booked onto it set aside, the moves
/// under way onto it or off it, and the domains it forwards.
#[derive(Default)]
struct Held {
    apps: Vec<String>,
    reserved_mb: u64,
    moving: Vec<MoveView>,
    forwards: Vec<DomainView>,
}

/// What each of the team's servers holds.
fn held<S: Stores>(state: &AppState<S>, read: &ServerList) -> BTreeMap<ServerId, Held> {
    let ServerList { servers, projects, placements, spreads, moving, .. } = read;
    // Its services' memory is taken as its apps' is (decision 0214).
    let served = |s: &ServerRecord| (s.id.clone(), Held { reserved_mb: s.services_mb, ..Held::default() });
    let mut held: BTreeMap<ServerId, Held> = servers.iter().map(served).collect();
    for placement in placements {
        let Some(project) = projects.iter().find(|p| p.id == placement.project) else { continue };
        let entry = held.entry(placement.server.clone()).or_default();
        entry.apps.push(app_name(project, placement.environment));
        entry.reserved_mb += placement.memory_mb;
    }
    // A production spread across the team's servers is under each of them too, by its home (decision 0178).
    for spread in spreads.iter().filter(|s| s.phase.runs()) {
        let Some(project) = projects.iter().find(|p| p.id == spread.project) else { continue };
        let home =
            placements.iter().find(|p| p.project == spread.project && p.environment == EnvTarget::Production);
        let Some(home) = home.filter(|home| home.server != spread.server) else { continue };
        let entry = held.entry(spread.server.clone()).or_default();
        entry.apps.push(spread_name(project, &home.server, spread.phase));
        entry.reserved_mb += spread.memory_mb;
    }
    for moved in moving {
        let Some(view) = move_view(projects, moved) else { continue };
        let target = held.entry(moved.to.clone()).or_default();
        if moved.phase.holds_room() {
            target.reserved_mb += moved.memory_mb;
        }
        target.moving.push(view.clone());
        held.entry(moved.from.clone()).or_default().moving.push(view);
    }
    let pinned = pinned_among(&read.domains, state.names_published.load(Ordering::Relaxed));
    let lingering = lingering_by(read.last_off.clone(), &pinned, placements, servers);
    for (server, domains) in forwarded(state, lingering, projects, servers) {
        held.entry(server).or_default().forwards = domains;
    }
    held
}

/// Every server whose agent has called, every server connected over SSH whose agent has not yet, and every server
/// made in a cloud account that is still installing itself.
pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<ServerView>>, Failure> {
    Ok(Json(views(&state, &team).await?))
}

/// Every server of `team` as `servers.list` shows it, by id.
pub(super) async fn views<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Vec<ServerView>, Failure> {
    let now = state.clock.now();
    // Asked at once: neither waits for the other.
    let (read, made) = tokio::join!(
        S::server_list(state, team, super::app_states::since(now), super::hygiene::since(now)),
        S::made_in_clouds(state, team)
    );
    let read = read.map_err(unavailable)?;
    let mut held = held(state, &read);
    let ServerList { servers, connections, words, hygiene, sending, .. } = read;
    let ssh = |id: &ServerId| connections.iter().find(|c| c.id == *id);
    let words = super::app_states::fresh_among(words, &servers, now);
    let mut states = super::app_states::states_of(&words, now);
    let mut hygiene = super::hygiene::shown(state, hygiene);
    let mut views: Vec<ServerView> = servers
        .iter()
        .map(|record| {
            let held = held.remove(&record.id).unwrap_or_default();
            let mut view = of_record(record, record.connection(now), ssh(&record.id), held);
            view.states = states.remove(&view.id);
            view.weft_logs = sending.contains(&record.id);
            view.hygiene = hygiene.remove(&record.id).filter(|_| record.standing != Standing::Retired);
            view
        })
        .collect();
    views.extend(connections.iter().filter(|c| servers.iter().all(|r| r.id != c.id)).map(not_installed));
    // Servers made in a cloud account are installing themselves until their agent calls.
    let made = made.unwrap_or_default();
    views.extend(made.iter().filter(|c| servers.iter().all(|r| r.id != c.id)).map(provisioning));
    views.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(views)
}

fn of_record(
    record: &ServerRecord,
    connection: Connection,
    ssh: Option<&ShownConnection>,
    held: Held,
) -> ServerView {
    let status = match (record.standing, connection) {
        (Standing::Retired, _) => "removed".to_owned(),
        (Standing::Draining, _) => "draining".to_owned(),
        (Standing::Active, Connection::Online) => "online".to_owned(),
        (Standing::Active, Connection::Offline) => "offline".to_owned(),
    };
    let now = record.last_seen;
    let timeline = provision_view(
        &record.id.to_string(),
        &status,
        record.address.is_some(),
        false,
        record.first_seen,
        now,
    );
    ServerView {
        id: record.id.to_string(),
        // A server removed before its agent called never said its version.
        agent_version: if record.agent_version.is_empty() {
            "-".to_owned()
        } else {
            record.agent_version.clone()
        },
        router_version: record.router_version.clone(),
        status,
        host: ssh.map(|c| format!("{}@{}", c.target.user, c.target.host)),
        first_seen: record.first_seen.as_millis(),
        last_seen: record.last_seen.as_millis(),
        memory_mb: record.memory_mb,
        address: record.address.map(|a| a.to_string()),
        room: room(record, connection, held.reserved_mb),
        runs_services: record.runs_services,
        reserved_mb: held.reserved_mb,
        apps: held.apps,
        labels: record.labels.iter().map(|l| l.as_str().to_owned()).collect(),
        add_key: None,
        install_command: None,
        ssh_key: ssh.map(key_held),
        keeps_ssh_key: ssh.and_then(key_kept),
        moving: held.moving,
        forwards: held.forwards,
        states: None,
        timeline,
        hygiene: None,
        weft_logs: false,
    }
}

/// What a server placement may still use has free, and how many more productions or projects' previews that holds, of
/// those its labels let it take; none for a server placement does not use (draining, removed or offline), whose memory it does not know, or
/// that takes neither.
fn room(record: &ServerRecord, connection: Connection, reserved_mb: u64) -> Option<RoomView> {
    let used = record.standing == Standing::Active && connection == Connection::Online;
    let memory = record.memory_mb.filter(|_| used)?;
    let takes = |label: &str| record.labels.iter().any(|l| l.as_str() == label);
    if !takes("prod") && !takes("preview") {
        return None;
    }
    let left = Room::left(memory, reserved_mb);
    let productions = if takes("prod") { left.productions } else { 0 };
    let previews = if takes("preview") { left.previews } else { 0 };
    Some(RoomView { productions, previews, free_mb: Some(left.free_mb), takes_memory: record.takes_memory })
}

fn not_installed(c: &ShownConnection) -> ServerView {
    let status = "not installed";
    ServerView {
        id: c.id.to_string(),
        agent_version: "-".to_owned(),
        router_version: None,
        status: status.to_owned(),
        host: Some(format!("{}@{}", c.target.user, c.target.host)),
        first_seen: c.created_at.as_millis(),
        // Its agent has not called (the contract's 0).
        last_seen: 0,
        memory_mb: None,
        address: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: add_key(c),
        install_command: install_command(c),
        ssh_key: Some(key_held(c)),
        keeps_ssh_key: key_kept(c),
        moving: Vec::new(),
        forwards: Vec::new(),
        states: None,
        room: None,
        runs_services: false,
        timeline: provision_view(&c.id.to_string(), status, false, false, c.created_at, c.created_at),
        hygiene: None,
        weft_logs: false,
    }
}

fn provisioning(c: &CloudServer) -> ServerView {
    let status = "provisioning";
    let has_address = c.machine.is_some();
    ServerView {
        id: c.id.to_string(),
        agent_version: "-".to_owned(),
        router_version: None,
        status: status.to_owned(),
        host: Some(format!("{} {}", c.kind.as_str(), c.region)),
        first_seen: c.created_at.as_millis(),
        // Its agent has not called (the contract's 0).
        last_seen: 0,
        memory_mb: None,
        address: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        install_command: None,
        ssh_key: None,
        keeps_ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
        states: None,
        room: None,
        runs_services: false,
        timeline: provision_view(&c.id.to_string(), status, has_address, false, c.created_at, c.created_at),
        hygiene: None,
        weft_logs: false,
    }
}

/// A provision timeline for servers still being made or installed; none once online and settled.
fn provision_view(
    id: &str,
    status: &str,
    has_address: bool,
    edge_pending: bool,
    started_at: weft_domain::Timestamp,
    now: weft_domain::Timestamp,
) -> Option<weft_contracts::TimelineView> {
    let live = matches!(status, "provisioning" | "not installed")
        || (matches!(status, "online" | "offline") && edge_pending);
    live.then(|| {
        weft_contracts::TimelineView::provision(
            format!("Server {id}"),
            Vec::new(),
            status,
            has_address,
            edge_pending,
            started_at,
            now,
        )
    })
}

/// `held` while Weft holds a key for a server connected over SSH, `revoked` once it holds none.
fn key_held(connection: &ShownConnection) -> String {
    if connection.public_key.is_some() { "held" } else { "revoked" }.to_owned()
}

/// Whether its team wants the key kept, while Weft holds one.
fn key_kept(connection: &ShownConnection) -> Option<bool> {
    connection.public_key.as_ref().map(|_| connection.keep_key)
}
