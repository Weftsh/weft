//! Weft's own lines from a server's agent or its router (decision 0939): `POST /v1/agent/weft-lines` passes a batch on
//! to the control plane's operator's PostHog project, while that server is switched on and not otherwise. Whose they are
//! is read from the caller's key. Nothing here waits for PostHog: `server_lines` holds the buffer.

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Extension, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use weft_contracts::weft_lines::{self, LinesTaken, WEFT_LINES_ROUTE, WeftLine, WeftLines, whole_words};
use weft_contracts::{ApiError, ErrorCode, LinesFrom};
use weft_domain::log_line::{FieldValue, Level, LogLine, Origin};
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{Clock, ServerStore};

use super::agent::unavailable;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::server_lines::ServerLines;
use crate::state::{AppState, Stores};

/// How far ahead of the control plane's clock a line may be dated, as a signed call may be.
const AHEAD_MS: u64 = 5 * 60 * 1_000;
/// Why a line is dropped here, as standard error is told it. Neither holds a word of what was sent.
const NO_MODULE: &str = "no module of Weft's wrote";
const NO_LEVEL: &str = "this release does not know the level";

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    let limit = DefaultBodyLimit::max(weft_lines::LARGEST_BATCH);
    Router::new().route(WEFT_LINES_ROUTE.1, post(record::<S>).layer(limit))
}

async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<WeftLines>, JsonRejection>,
) -> Response {
    match body {
        Ok(Json(batch)) => taken(&state, &agent, batch).await.map(Json).into_response(),
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            let why = format!("a batch of lines is at most {} KB", weft_lines::LARGEST_BATCH / 1024);
            (StatusCode::PAYLOAD_TOO_LARGE, Json(ApiError::new(ErrorCode::InvalidInput, why))).into_response()
        }
        Err(rejection) => Failure::from(rejection).into_response(),
    }
}

/// Passes `batch` on if its server is switched on as this is asked, and says from which level to go on sending.
async fn taken<S: Stores>(
    state: &AppState<S>,
    agent: &AgentCaller,
    batch: WeftLines,
) -> Result<LinesTaken, Failure> {
    let server = agent.speaking_for(state, &batch.server).await?;
    let Some(way_in) = &state.server_lines else { return Ok(LinesTaken::default()) };
    let lines_from = LinesFrom::level(way_in.level());
    let on = state.servers.sending_lines(&agent.team).await.map_err(unavailable)?.contains(&server);
    if !on || lines_from.is_none() {
        return Ok(LinesTaken::default());
    }
    pass_on(way_in, &agent.team, &server, batch, state.clock.now());
    Ok(LinesTaken { lines_from })
}

fn pass_on(way_in: &ServerLines, team: &TeamId, server: &ServerId, batch: WeftLines, now: Timestamp) {
    for said in batch.lines {
        let Some(origin) = Origin::of_server(batch.program.into(), &said.module, &batch.release) else {
            way_in.count_dropped(NO_MODULE, 1);
            continue;
        };
        let Some(level) = Level::parse(&said.level) else {
            way_in.count_dropped(NO_LEVEL, 1);
            continue;
        };
        way_in.give(server, line(said, origin, level, team, server, now), now);
    }
}

/// The line `server` sent, as `team`'s and its own whatever it says of that. What of it may leave is
/// `LogLine::leaving`'s to say, as of the control plane's own.
fn line(
    said: WeftLine,
    origin: Origin,
    level: Level,
    team: &TeamId,
    server: &ServerId,
    now: Timestamp,
) -> LogLine {
    let own = [("server", server.to_string()), ("team", team.to_string())];
    let fields = said.fields.into_iter().map(|field| (field.name.to_string(), field.value.into()));
    let mut fields: Vec<(String, FieldValue)> =
        fields.filter(|(name, _)| own.iter().all(|(set, _)| set != name)).collect();
    fields.extend(own.map(|(name, id)| (name.to_owned(), FieldValue::Text(id))));
    let ahead = said.at > now.as_millis().saturating_add(AHEAD_MS);
    LogLine {
        at: if ahead { now } else { Timestamp::from_millis(said.at) },
        level,
        origin,
        request_id: None,
        message: whole_words(said.message),
        fields,
    }
}
