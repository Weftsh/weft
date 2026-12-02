//! `logs.get`, and the agent route that feeds it (`POST /v1/agent/logs`).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use serde::Deserialize;
use weft_contracts::{ErrorCode, LogBatch, LogLineView, LogView};
use weft_domain::{ProjectId, Timestamp};
use weft_ports::NewLogLine;

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// How many lines a read returns when it does not say.
const DEFAULT_LINES: usize = 100;

#[derive(Debug, Deserialize)]
pub(super) struct LogQuery {
    after: Option<u64>,
    lines: Option<usize>,
}

pub(super) async fn get<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    Query(query): Query<LogQuery>,
) -> Result<Json<LogView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let lines = state.logs().read(&project.id, query.after, query.lines.unwrap_or(DEFAULT_LINES)).await?;
    let next = lines.last().map_or(query.after.unwrap_or(0), |line| line.seq);
    let lines = lines
        .into_iter()
        .map(|l| LogLineView {
            seq: l.seq,
            revision: l.revision,
            process: l.process,
            at: l.at.as_millis(),
            text: l.text,
        })
        .collect();
    Ok(Json(LogView { lines, next }))
}

/// Keeps a batch of lines from an agent, grouped by project. Lines for a project that is not its team's are
/// not kept (decision 0041), and the answer counts only the lines that were.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<LogBatch>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(batch) = body?;
    agent.as_server(&batch.server)?;
    let mut count = 0;
    let mut by_project: BTreeMap<String, Vec<NewLogLine>> = BTreeMap::new();
    for line in batch.lines {
        by_project.entry(line.project).or_default().push(NewLogLine {
            revision: line.revision,
            process: line.process,
            at: Timestamp::from_millis(line.at),
            text: line.text,
        });
    }
    let ours = state.projects().list(&agent.team).await?;
    for (project, lines) in by_project {
        let project =
            ProjectId::parse(&project).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
        if ours.iter().any(|p| p.id == project) {
            count += lines.len();
            state.logs().record(&project, lines).await?;
        }
    }
    Ok(Json(serde_json::json!({ "kept": count })))
}
