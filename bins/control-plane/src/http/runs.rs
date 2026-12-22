//! `runs.create` and `runs.get` (decision 0083): a one-off command queued for the server its app runs on, read
//! back with what it printed; and its server's report of how it ended (`POST /v1/agent/jobs/{id}/report`).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use weft_application::{Run, RunError, Runs};
use weft_contracts::{ErrorCode, Report, RunLine, RunOutput, RunView, StartRun, run_process};
use weft_domain::{JobId, Project, RevisionId, RunCommand, RunEnd, RunState, ServerId};
use weft_ports::{Clock, Ids, JobQueueError};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};
use crate::writing::writing;

/// The two operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/runs", post(create::<S>))
        .route("/v1/projects/{name}/runs/{id}", get(read::<S>))
}

pub(super) fn runs<S: Stores>(
    state: &AppState<S>,
) -> Runs<'_, S::Jobs, S::Deployments, S::Servers, dyn Ids, dyn Clock> {
    Runs {
        jobs: &state.jobs,
        deployments: &state.deployments,
        servers: &state.servers,
        ids: &*state.ids,
        clock: &*state.clock,
        policy: state.build_policy,
    }
}

async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<StartRun>, JsonRejection>,
) -> Result<Json<RunView>, Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    let command = RunCommand::parse(&input.command)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let deployment = match input.deployment.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => Some(RevisionId::parse(id).map_err(|_| unknown_deployment(id))?),
        None => None,
    };
    let run = writing(runs(&state).start(&project, deployment.as_ref(), command)).await?;
    Ok(Json(view(&project, &run)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunQuery {
    after: Option<u64>,
}

/// The most of a run's lines one read returns; the next read takes up from `next`.
const LINES_PER_READ: usize = 1_000;

async fn read<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
    Query(query): Query<RunQuery>,
) -> Result<Json<RunOutput>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let unknown = || Failure::new(ErrorCode::NotFound, format!("no run {id} in this project"));
    let id = JobId::parse(&id).map_err(|_| unknown())?;
    // The run before its lines: a run read as ended has sent every line it printed, since its server sends them
    // before it reports (decision 0083).
    let (run, ended) = runs(&state).get(&project.id, &id).await?;
    crate::hooks::deploys_ended(&state, ended).await;
    let process = run_process(id.as_str());
    let (lines, next) =
        state.logs().of_process(&project.id, &process, query.after.unwrap_or(0), LINES_PER_READ).await?;
    let lines = lines
        .into_iter()
        .map(|line| RunLine { seq: line.seq, at: line.at.as_millis(), text: line.text })
        .collect();
    Ok(Json(RunOutput { run: view(&project, &run), lines, next }))
}

/// A run's end, from its server's report under the lease it holds: its exit code when the command ran to its end,
/// else why it did not.
pub(super) async fn report<S: Stores>(
    state: &AppState<S>,
    job: &JobId,
    server: &ServerId,
    report: Report,
) -> Result<Json<serde_json::Value>, Failure> {
    let end = match (report.exit_code, report.succeeded) {
        (Some(code), _) => RunEnd::Exited(code),
        (None, true) => RunEnd::Exited(0),
        (None, false) => {
            let why = report.detail.unwrap_or_else(|| "the command did not run".to_owned());
            RunEnd::Stopped(why.chars().take(500).collect())
        }
    };
    let run = runs(state).report(job, server, &end).await?;
    Ok(Json(serde_json::json!({ "run": run.id.to_string(), "state": run.state.as_str() })))
}

fn view(project: &Project, run: &Run) -> RunView {
    let (exit_code, detail) = match &run.state {
        RunState::Ended(end) => (end.exit_code(), end.outcome().err()),
        RunState::Queued | RunState::Running => (None, None),
    };
    RunView {
        id: run.id.to_string(),
        project: project.name.to_string(),
        deployment: run.revision.to_string(),
        environment: run.environment.as_str().to_owned(),
        command: run.command.to_string(),
        server: run.server.to_string(),
        state: run.state.as_str().to_owned(),
        exit_code,
        detail,
        created_at: run.created_at.as_millis(),
    }
}

fn unknown_deployment(id: &str) -> Failure {
    Failure::new(ErrorCode::NotFound, format!("no deployment {id} in this project"))
}

impl From<RunError> for Failure {
    fn from(error: RunError) -> Self {
        let code = match &error {
            RunError::Queue(JobQueueError::UnknownJob(_))
            | RunError::NoProduction { .. }
            | RunError::Unknown(_) => ErrorCode::NotFound,
            RunError::Queue(JobQueueError::Lease(_) | JobQueueError::Full(_))
            | RunError::NotReady { .. }
            | RunError::NotPlaced { .. } => ErrorCode::Conflict,
            RunError::Queue(JobQueueError::Unavailable(_)) | RunError::Servers(_) => ErrorCode::Unavailable,
            RunError::Deploy(error) => return error.clone().into(),
        };
        Self::new(code, error.to_string())
    }
}
