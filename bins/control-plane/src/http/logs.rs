//! `logs.get` and `deployments.logs`, and the agent route that feeds them (`POST /v1/agent/logs`).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use serde::Deserialize;
use weft_contracts::{ErrorCode, LogBatch, LogLineView, LogView};
use weft_domain::{ProjectId, RevisionId, Timestamp};
use weft_ports::{LogLine, NewLogLine};

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// How many lines a read returns when it does not say.
const DEFAULT_LINES: usize = 100;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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
    Ok(Json(view(lines, query.after)))
}

/// What a deployment's build printed. Only a deployment of this project: an id from anywhere else is not
/// found, whatever is kept under it.
pub(super) async fn build<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
    Query(query): Query<LogQuery>,
) -> Result<Json<LogView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let unknown = || Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project"));
    let revision = RevisionId::parse(&id).map_err(|_| unknown())?;
    state.deployments().get(&project.id, &revision).await?.ok_or_else(unknown)?;
    let lines = state.logs().build_log(&project.id, &revision, query.after, query.lines).await?;
    Ok(Json(view(lines, query.after)))
}

/// Lines as a reader gets them, and where to read from next: the last line's `seq`, or the `after` asked for.
fn view(lines: Vec<LogLine>, after: Option<u64>) -> LogView {
    let next = lines.last().map_or(after.unwrap_or(0), |line| line.seq);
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
    LogView { lines, next }
}

/// Keeps a batch of lines from an agent, grouped by project. Lines for a project that is not its team's are
/// not kept (decision 0041), and the answer counts only the lines that were: a batch is never refused for one of them,
/// since its agent would send it again.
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
        by_project.entry(line.project.into()).or_default().push(NewLogLine {
            revision: line.revision.into(),
            process: line.process.into(),
            at: Timestamp::from_millis(line.at),
            text: line.text.into(),
        });
    }
    let (ours, now) = (state.projects().list(&agent.team).await?, state.clock.now());
    for (project, lines) in by_project {
        let project = ProjectId::parse(&project).ok().filter(|id| ours.iter().any(|p| p.id == *id));
        if let Some(project) = project {
            count += lines.len();
            state.logs().record(&project, lines, now).await?;
        }
    }
    Ok(Json(serde_json::json!({ "kept": count })))
}
