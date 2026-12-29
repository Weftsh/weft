//! How a job went, as the server that held it reports, and what follows from its end (`weft_contracts::AGENT_ROUTES`).

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use weft_application::{BuildError, BuildNotes, Ended, Reported};
use weft_contracts::Report;
use weft_domain::{BuildEnd, EnvTarget, Job, JobId, JobKind, RevisionStatus, ServerId, TeamId};
use weft_ports::{JobQueue, JobQueueError};

use super::agent::{job, unavailable};
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) async fn report<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
    body: Result<Json<Report>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let (job, server) = (job(&id)?, agent.as_server(&report.server)?);
    // A run's report says how its command ended, and changes no deployment (decision 0083).
    let Some(job) = state.jobs.get(&job).await.map_err(unavailable)? else {
        return Err(BuildError::from(JobQueueError::UnknownJob(job)).into());
    };
    if job.kind.is_run() {
        return super::runs::report(&state, &job.id, &server, report).await;
    }
    // What skipped it wins over `succeeded`, which an agent sets false beside it for older control planes.
    let end = match (report.skipped, report.succeeded) {
        (Some(why), _) => BuildEnd::Skipped(why.into()),
        (None, true) => BuildEnd::Ready,
        (None, false) => BuildEnd::Failed(report.detail.unwrap_or_else(|| "the build failed".into())),
    };
    // A report is small: a misbehaving agent cannot fill the store with warnings.
    let warnings: Vec<String> = report.warnings.into_iter().take(MAX_WARNINGS).map(String::from).collect();
    let failed = match &end {
        BuildEnd::Failed(why) => Some(why.clone()),
        BuildEnd::Ready | BuildEnd::Skipped(_) => None,
    };
    let (commit, commit_message) = (report.commit.map(String::from), report.commit_message.map(String::from));
    let said = BuildNotes { warnings, commit, commit_message };
    let Reported { revision, project, ready } = state.builds().report_of(&job, &server, end, said).await?;
    // A prebuild that failed ends its deploy, whose own job may never be reported (decision 0094).
    if job.kind.is_deploy() || job.kind.is_ahead() {
        crate::hooks::deploy_reported(&state, Ended::of(&job, revision.clone()), project).await;
    } else {
        deploy_over(&state, &agent.team, &revision).await;
    }
    // What a ready build runs, for a person to see (decision 0080): the report was its lease holder's, or refused.
    if let Some(running) = report.running {
        state.deployments().describe(&revision, running).await?;
    }
    if let Some(why) = failed {
        rebuild_failed(&state, &agent.team, &server, &job, &revision, &why).await?;
    }
    // A build that went live moves routing tables: the team's held claims look again (decision 0043).
    state.changes.announce(Some(&agent.team)).await;
    if revision.status == RevisionStatus::Ready && revision.environment == EnvTarget::Production {
        live_url_event(&state, &agent.team, &revision, ready).await;
    }
    Ok(Json(serde_json::json!({ "revision": revision.id.to_string() })))
}

/// What follows a deployment's end: a deploy's folder goes once its build has ended (decision 0096; a prebuild's report
/// ends nothing), and the pull requests of its branch are told.
pub(super) async fn deploy_over<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    revision: &weft_domain::Revision,
) {
    if revision.status != RevisionStatus::Building {
        super::uploads::ended(state, team, &revision.project, &revision.id).await;
    }
    state.tell_pull_requests(&revision.project, &revision.branch);
}

/// `rebuild_failed` for the job `id`.
pub(super) async fn move_failed<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    id: &JobId,
    revision: &weft_domain::Revision,
    why: &str,
) -> Result<(), Failure> {
    let Some(job) = state.jobs.get(id).await.map_err(unavailable)? else { return Ok(()) };
    rebuild_failed(state, team, server, &job, revision, why).await
}

/// A rebuild of `revision` that failed on a server an app it runs as was moving to is that move's stage failing
/// (decision 0071): the move is cancelled and the app stays where it was. Where production was pointed at it, the
/// activity log says what it goes on serving (decision 0036).
async fn rebuild_failed<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    job: &Job,
    revision: &weft_domain::Revision,
    why: &str,
) -> Result<(), Failure> {
    let JobKind::Build { project, again: Some(again), .. } = &job.kind else { return Ok(()) };
    let apps = state.deployments().runs_as(revision).await?;
    if &again.server == server && state.moving(team).stage_failed(server, project, &apps, why).await? {
        state.changes.announce(Some(team)).await;
    }
    if apps.contains(&EnvTarget::Production) {
        super::standing_in::failed(state, team, server, revision, why).await?;
    }
    Ok(())
}

/// The funnel's last step (decision 0028): production went live, the project's first time or again, by how many of its
/// deployments stood `ready` as it did, which is read here for a report that did not look.
async fn live_url_event<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    revision: &weft_domain::Revision,
    ready: Option<usize>,
) {
    if state.analytics.is_none() {
        return;
    }
    let ready = match ready {
        Some(ready) => ready,
        None => match state.deployments().list(&revision.project).await {
            Ok(list) => list.ready_in_production(),
            Err(_) => return,
        },
    };
    let properties = std::collections::BTreeMap::from([
        ("project".to_owned(), (&revision.project).into()),
        ("first".to_owned(), (ready == 1).into()),
    ]);
    state.capture(team, weft_domain::funnel::LIVE_URL, properties);
}

/// The most warnings one build records.
const MAX_WARNINGS: usize = 50;

#[cfg(test)]
#[path = "agent_report_tests.rs"]
mod tests;
