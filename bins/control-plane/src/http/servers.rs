//! `servers.list`, `servers.connect` and `servers.install_script` (decision 0016).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::{InstallSettings, install_script};
use weft_contracts::{ConnectServer, ErrorCode, InstallScript, ServerConnected, ServerView};
use weft_domain::Connection;
use weft_ports::ServerStore;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Every server whose agent has called, and every server connected over SSH whose agent has not yet.
pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
) -> Result<Json<Vec<ServerView>>, Failure> {
    let servers = state.servers().list().await.map_err(unavailable)?;
    let connections = state.servers.connections().await.map_err(unavailable)?;
    let host = |id: &weft_domain::ServerId| {
        connections.iter().find(|c| c.id == *id).map(|c| format!("{}@{}", c.target.user, c.target.host))
    };
    let mut views: Vec<ServerView> = servers
        .iter()
        .map(|(record, connection)| ServerView {
            id: record.id.to_string(),
            agent_version: record.agent_version.clone(),
            status: match connection {
                Connection::Online => "online".to_owned(),
                Connection::Offline => "offline".to_owned(),
            },
            host: host(&record.id),
            first_seen: record.first_seen.as_millis(),
            last_seen: record.last_seen.as_millis(),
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
        }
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
    let sudo = if target.user == "root" { "bash" } else { "sudo bash" };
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
            install: format!("weft servers install-script {} | {ssh} {sudo}", connection.id),
        }),
    ))
}

pub(super) async fn install_script_of<S: Stores>(
    State(state): State<AppState<S>>,
    Path(id): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    let connection = state.connect().connection(&id).await?;
    let agent_token = state.agent_token.as_deref().ok_or_else(|| {
        Failure::new(
            ErrorCode::Unavailable,
            "agents are off on this control plane: its operator sets WEFT_AGENT_TOKEN",
        )
    })?;
    let settings = InstallSettings {
        server: &connection.id,
        control_plane: &state.public_url,
        agent_token,
        releases: &state.releases_url,
        version: &state.release_version,
    };
    let script =
        install_script(&settings).map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(Json(InstallScript { id: connection.id.to_string(), script }))
}
