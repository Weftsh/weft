//! `servers.list`, `servers.connect`, `servers.install_script` and `servers.install` (decision 0016).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::{InstallSettings, LabelServerError, Release, install_script};
use weft_contracts::{
    ConnectServer, ErrorCode, InstallScript, LabelServer, ServerConnected, ServerInstalled, ServerView,
};
use weft_domain::{Connection, EnvTarget, ServerId, Standing};
use weft_ports::{ProjectStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The apps placed on each server (`shop`, `shop previews`), and the memory they set aside there.
async fn placed_apps<S: Stores>(
    state: &AppState<S>,
) -> Result<BTreeMap<ServerId, (Vec<String>, u64)>, Failure> {
    let placements = state.servers.placements().await.map_err(unavailable)?;
    let projects = state.projects.list(&state.team).await.map_err(unavailable)?;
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
) -> Result<Json<Vec<ServerView>>, Failure> {
    let servers = state.servers().list().await.map_err(unavailable)?;
    let placed = placed_apps(&state).await?;
    let connections = state.servers.connections().await.map_err(unavailable)?;
    let host = |id: &weft_domain::ServerId| {
        connections.iter().find(|c| c.id == *id).map(|c| format!("{}@{}", c.target.user, c.target.host))
    };
    let mut views: Vec<ServerView> = servers
        .iter()
        .map(|(record, connection)| ServerView {
            id: record.id.to_string(),
            agent_version: record.agent_version.clone(),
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
            reserved_mb: placed.get(&record.id).map_or(0, |(_, mb)| *mb),
            apps: placed.get(&record.id).map(|(apps, _)| apps.clone()).unwrap_or_default(),
            labels: record.labels.iter().map(|l| l.as_str().to_owned()).collect(),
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
            reserved_mb: 0,
            apps: Vec::new(),
            labels: Vec::new(),
        }
    }));
    // Servers made in a cloud account are installing themselves until their agent calls.
    let made =
        state.clouds().accounts().await.map(|accounts| accounts.into_iter().flat_map(|(_, s)| s).collect());
    let made: Vec<weft_domain::CloudServer> = made.unwrap_or_default();
    views.extend(made.iter().filter(|c| servers.iter().all(|(r, _)| r.id != c.id)).map(|c| ServerView {
        id: c.id.to_string(),
        agent_version: "-".to_owned(),
        status: "provisioning".to_owned(),
        host: Some(format!("{} {}", c.kind.as_str(), c.region)),
        first_seen: c.created_at.as_millis(),
        last_seen: c.created_at.as_millis(),
        memory_mb: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
    }));
    views.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Json(views))
}

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    body: Result<Json<ConnectServer>, JsonRejection>,
) -> Result<(StatusCode, Json<ServerConnected>), Failure> {
    let Json(input) = body?;
    let connection =
        state.connect().connect(&input.host, input.user.as_deref(), input.port.as_deref()).await?;
    let target = &connection.target;
    let ssh = if target.port == 22 {
        format!("ssh {}@{}", target.user, target.host)
    } else {
        format!("ssh -p {} {}@{}", target.port, target.user, target.host)
    };

    Ok((
        StatusCode::CREATED,
        Json(ServerConnected {
            id: connection.id.to_string(),
            ssh: format!("{}@{}:{}", target.user, target.host, target.port),
            add_key: format!(
                "{ssh} \"mkdir -p ~/.ssh && echo '{}' >> ~/.ssh/authorized_keys\"",
                connection.public_key
            ),
            public_key: connection.public_key.clone(),
            install: format!("weft servers install {}", connection.id),
        }),
    ))
}

/// What every server's install is given: where its agent calls, with which token, and what to download.
pub(super) fn release<S: Stores>(state: &AppState<S>) -> Result<Release<'_>, Failure> {
    let agent_token = state.agent_token.as_deref().ok_or_else(|| {
        Failure::new(
            ErrorCode::Unavailable,
            "agents are off on this control plane: its operator sets WEFT_AGENT_TOKEN",
        )
    })?;
    Ok(Release {
        control_plane: &state.public_url,
        agent_token,
        releases: &state.releases_url,
        version: &state.release_version,
    })
}

pub(super) async fn install_script_of<S: Stores>(
    State(state): State<AppState<S>>,
    Path(id): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    let connection = state.connect().connection(&id).await?;
    let release = release(&state)?;
    let settings = InstallSettings {
        server: &connection.id,
        control_plane: release.control_plane,
        agent_token: release.agent_token,
        releases: release.releases,
        version: release.version,
    };
    let script =
        install_script(&settings).map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(Json(InstallScript { id: connection.id.to_string(), script }))
}

/// Installs Weft on the server over SSH: checks it first, and installs nothing on a server that cannot run it.
pub(super) async fn install<S: Stores>(
    State(state): State<AppState<S>>,
    Path(id): Path<String>,
) -> Result<Json<ServerInstalled>, Failure> {
    let installed = state.install().install(&id, &release(&state)?).await?;
    Ok(Json(ServerInstalled {
        id: installed.server.to_string(),
        system: installed.check.system,
        arch: installed.check.arch.as_str().to_owned(),
        warnings: installed.check.warnings,
        log: installed.log,
    }))
}

/// Sets what a server takes, and shows it as `weft servers list` would.
pub(super) async fn label<S: Stores>(
    State(state): State<AppState<S>>,
    Path(id): Path<String>,
    body: Result<Json<LabelServer>, JsonRejection>,
) -> Result<Json<ServerView>, Failure> {
    let Json(input) = body?;
    state.servers().label(&id, &input.labels).await.map_err(|error| {
        let code = match &error {
            LabelServerError::Label(_) => ErrorCode::InvalidInput,
            LabelServerError::NoSuchServer(_) => ErrorCode::NotFound,
            LabelServerError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Failure::new(code, error.to_string())
    })?;
    let Json(views) = list(State(state)).await?;
    views
        .into_iter()
        .find(|view| view.id == id)
        .map(Json)
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("no server {id}")))
}
