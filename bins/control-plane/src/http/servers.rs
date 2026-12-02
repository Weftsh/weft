//! `servers.list`.

use axum::Json;
use axum::extract::State;
use weft_contracts::ServerView;
use weft_domain::Connection;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
) -> Result<Json<Vec<ServerView>>, Failure> {
    let servers = state.servers().list().await.map_err(unavailable)?;
    Ok(Json(
        servers
            .into_iter()
            .map(|(record, connection)| ServerView {
                id: record.id.to_string(),
                agent_version: record.agent_version,
                status: match connection {
                    Connection::Online => "online".to_owned(),
                    Connection::Offline => "offline".to_owned(),
                },
                first_seen: record.first_seen.as_millis(),
                last_seen: record.last_seen.as_millis(),
            })
            .collect(),
    ))
}
