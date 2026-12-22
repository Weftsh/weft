//! `jobs.enqueue` and `jobs.list` (decision 0057): a project's background jobs, queued by its people, its agent
//! tokens with production in reach, and its own production app with the key it was given (`WEFT_TOKEN`).
//! Production's server delivers each once it is due.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use weft_application::BackgroundJobs;
use weft_application::background_jobs::request;
use weft_contracts::{EnqueueJob, JobList, JobView};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};
use crate::writing::writing;

/// The two operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route("/v1/projects/{name}/jobs", post(enqueue::<S>).get(list::<S>))
}

fn jobs<S: Stores>(
    state: &AppState<S>,
) -> BackgroundJobs<'_, S::BackgroundJobs, dyn weft_ports::Ids, dyn weft_ports::Clock> {
    BackgroundJobs {
        jobs: state.background_jobs.as_ref(),
        ids: state.ids.as_ref(),
        clock: state.clock.as_ref(),
    }
}

async fn enqueue<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<EnqueueJob>, JsonRejection>,
) -> Result<Json<JobView>, Failure> {
    let Json(input) = body?;
    let asked = request(&input.path, input.body(), input.delay.as_deref(), input.attempts.as_deref())?;
    let project = state.projects().get(&team, &name).await?;
    let job = writing(jobs(&state).enqueue(&project, asked)).await?;
    Ok(Json(JobView::of(&job)))
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<JobList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let listed = jobs(&state).list(&project).await?;
    Ok(Json(JobList { project: project.name.to_string(), jobs: listed.iter().map(JobView::of).collect() }))
}
