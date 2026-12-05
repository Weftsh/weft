//! `servers.list`, `servers.connect`, `servers.install_script` and `servers.install` (decision 0016, with a one-time
//! password since decision 0070), and `servers.remove` (decision 0063).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::{CloudError, LabelServerError, Release, RemoveError, TakenOff, UNINSTALL_BY_HAND};
use weft_contracts::{
    ConnectServer, ErrorCode, InstallScript, InstallServer, LabelServer, ServerConnected, ServerInstalled,
    ServerRemoved, ServerView,
};
use weft_domain::{Connection, EnvTarget, ServerConnection, ServerId, SshTarget, Standing, TeamId};
use weft_ports::{ProjectStore, ServerStore};

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The apps placed on each server (`shop`, `shop previews`), and the memory they set aside there.
async fn placed_apps<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<BTreeMap<ServerId, (Vec<String>, u64)>, Failure> {
    let placements = state.servers.placements().await.map_err(unavailable)?;
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let mut apps: BTreeMap<ServerId, (Vec<String>, u64)> = BTreeMap::new();
    for placement in placements {
        let Some(project) = projects.iter().find(|p| p.id == placement.project) else { continue };
        let name = match placement.environment {
            EnvTarget::Production => project.name.to_string(),
            EnvTarget::Preview => format!("{} previews", project.name),
        };
        let entry = apps.entry(placement.server).or_default();
        entry.0.push(name);
        entry.1 += placement.memory_mb;
    }
    Ok(apps)
}

/// Every server whose agent has called, and every server connected over SSH whose agent has not yet.
pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<ServerView>>, Failure> {
    let servers = state.servers().list(&team).await.map_err(unavailable)?;
    let placed = placed_apps(&state, &team).await?;
    let connections = state.servers.connections(&team).await.map_err(unavailable)?;
    let host = |id: &weft_domain::ServerId| {
        connections.iter().find(|c| c.id == *id).map(|c| format!("{}@{}", c.target.user, c.target.host))
    };
    let ssh_key = |id: &weft_domain::ServerId| {
        let connection = connections.iter().find(|c| c.id == *id)?;
        Some(if connection.key.is_some() { "held" } else { "revoked" }.to_owned())
    };
    let mut views: Vec<ServerView> = servers
        .iter()
        .map(|(record, connection)| ServerView {
            id: record.id.to_string(),
            // A server removed before its agent called never said its version.
            agent_version: if record.agent_version.is_empty() {
                "-".to_owned()
            } else {
                record.agent_version.clone()
            },
            status: match (record.standing, connection) {
                (Standing::Retired, _) => "removed".to_owned(),
                (Standing::Draining, _) => "draining".to_owned(),
                (Standing::Active, Connection::Online) => "online".to_owned(),
                (Standing::Active, Connection::Offline) => "offline".to_owned(),
            },
            host: host(&record.id),
            first_seen: record.first_seen.as_millis(),
            last_seen: record.last_seen.as_millis(),
            memory_mb: record.memory_mb,
            address: record.address.map(|a| a.to_string()),
            reserved_mb: placed.get(&record.id).map_or(0, |(_, mb)| *mb),
            apps: placed.get(&record.id).map(|(apps, _)| apps.clone()).unwrap_or_default(),
            labels: record.labels.iter().map(|l| l.as_str().to_owned()).collect(),
            add_key: None,
            ssh_key: ssh_key(&record.id),
        })
        .collect();
    views.extend(connections.iter().filter(|c| servers.iter().all(|(r, _)| r.id != c.id)).map(|c| {
        ServerView {
            id: c.id.to_string(),
            agent_version: "-".to_owned(),
            status: "not installed".to_owned(),
            host: host(&c.id),
            first_seen: c.created_at.as_millis(),
            last_seen: c.created_at.as_millis(),
            memory_mb: None,
            address: None,
            reserved_mb: 0,
            apps: Vec::new(),
            labels: Vec::new(),
            add_key: add_key(c),
            ssh_key: ssh_key(&c.id),
        }
    }));
    // Servers made in a cloud account are installing themselves until their agent calls.
    let made = state
        .clouds(&team)
        .accounts()
        .await
        .map(|accounts| accounts.into_iter().flat_map(|(_, s)| s).collect());
    let made: Vec<weft_domain::CloudServer> = made.unwrap_or_default();
    views.extend(made.iter().filter(|c| servers.iter().all(|(r, _)| r.id != c.id)).map(|c| ServerView {
        id: c.id.to_string(),
        agent_version: "-".to_owned(),
        status: "provisioning".to_owned(),
        host: Some(format!("{} {}", c.kind.as_str(), c.region)),
        first_seen: c.created_at.as_millis(),
        last_seen: c.created_at.as_millis(),
        memory_mb: None,
        address: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        ssh_key: None,
    }));
    views.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Json(views))
}

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ConnectServer>, JsonRejection>,
) -> Result<(StatusCode, Json<ServerConnected>), Failure> {
    let Json(input) = body?;
    let connection =
        state.connect().connect(&team, &input.host, input.user.as_deref(), input.port.as_deref()).await?;
    let target = &connection.target;
    Ok((
        StatusCode::CREATED,
        Json(ServerConnected {
            id: connection.id.to_string(),
            ssh: format!("{}@{}:{}", target.user, target.host, target.port),
            add_key: add_key(&connection).unwrap_or_default(),
            public_key: connection.key.as_ref().map(|key| key.public_key.clone()).unwrap_or_default(),
            install: format!("weft servers install {}", connection.id),
        }),
    ))
}

/// The command that adds the server's own public key to the user Weft connects as, while Weft holds one.
fn add_key(connection: &ServerConnection) -> Option<String> {
    Some(add_key_to(&connection.target, &connection.key.as_ref()?.public_key))
}

/// The command that adds `public_key` to the user Weft connects to `target` as.
pub(super) fn add_key_to(target: &SshTarget, public_key: &str) -> String {
    let ssh = if target.port == 22 {
        format!("ssh {}@{}", target.user, target.host)
    } else {
        format!("ssh -p {} {}@{}", target.port, target.user, target.host)
    };
    format!("{ssh} \"mkdir -p ~/.ssh && echo '{public_key}' >> ~/.ssh/authorized_keys\"")
}

/// What every server's install is given: where its agent calls, the server's own key, and what to download.
pub(super) fn release<'a, S: Stores>(state: &'a AppState<S>, team: &'a TeamId) -> Release<'a> {
    Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team,
        releases: &state.releases_url,
        version: &state.release_version,
    }
}

pub(super) async fn install_script_of<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    let connection = state.connect().connection(&team, &id).await?;
    let script = release(&state, &team)
        .script_for(&connection.id)
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(Json(InstallScript { id: connection.id.to_string(), script }))
}

/// Installs Weft on the server over SSH: checks it first, and installs nothing on a server that cannot run it.
/// With a one-time password, Weft signs in with it once to add its key (decision 0070), and keeps it nowhere.
pub(super) async fn install<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
    body: Result<Option<Json<InstallServer>>, JsonRejection>,
) -> Result<Json<ServerInstalled>, Failure> {
    let password = body?.and_then(|Json(input)| input.password);
    let installed = state.install().install(&id, &release(&state, &team), password.as_deref()).await?;
    Ok(Json(ServerInstalled {
        id: installed.server.to_string(),
        system: installed.check.system,
        arch: installed.check.arch.as_str().to_owned(),
        warnings: installed.check.warnings,
        log: installed.log,
    }))
}

/// Removes a server Weft did not make in a cloud: one it did is destroyed there instead (`servers.destroy`).
pub(super) async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Json<ServerRemoved>, Failure> {
    match state.clouds(&team).server(&id).await {
        Ok(made) => {
            let cloud = made.kind.as_str().to_owned();
            return Err(RemoveError::MadeInCloud { server: id, cloud }.into());
        }
        Err(CloudError::NoSuchServer(_)) => {}
        Err(other) => return Err(other.into()),
    }
    let repoint = super::drain::forwarded_by(&state, &team, &id).await?;
    let taken_off = state.removal().remove(&team, &id, state.clock.now()).await?;
    let done = matches!(taken_off, TakenOff::Done | TakenOff::KeyLeft { .. });
    let left = match taken_off {
        TakenOff::Done | TakenOff::NeverInstalled => None,
        TakenOff::KeyLeft { line, why } => Some(format!(
            "Weft could not take its SSH key off {id} ({why}), and holds it no more: remove this line from \
             ~/.ssh/authorized_keys there:\n  {line}"
        )),
        TakenOff::Not(why) => Some(format!(
            "Weft could not take itself off {id} ({why}): run `{UNINSTALL_BY_HAND}` on it to stop its agent, router \
             and apps and remove what they kept"
        )),
    };
    Ok(Json(ServerRemoved { id, taken_off: done, left, repoint }))
}

/// Sets what a server takes, and shows it as `weft servers list` would.
pub(super) async fn label<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
    body: Result<Json<LabelServer>, JsonRejection>,
) -> Result<Json<ServerView>, Failure> {
    let Json(input) = body?;
    state.servers().label(&team, &id, &input.labels).await.map_err(|error| {
        let code = match &error {
            LabelServerError::Label(_) => ErrorCode::InvalidInput,
            LabelServerError::NoSuchServer(_) => ErrorCode::NotFound,
            LabelServerError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Failure::new(code, error.to_string())
    })?;
    let Json(views) = list(State(state), Team(team)).await?;
    views
        .into_iter()
        .find(|view| view.id == id)
        .map(Json)
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("no server {id}")))
}
