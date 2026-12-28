//! Background jobs' deliveries (decision 0057, `specs/tla/BackgroundJobs.tla`): the agent of the server
//! production runs on claims its projects' due jobs, each handed to one server at a time, and reports how each
//! went. A claim looks first, in one statement, and claims only where that look saw something due
//! (`crate::delivery_reads`): what is handed out is decided there, under the job's lock. One with nothing due is held,
//! as a build's is (decision 0043), until a job is queued or reported (a change of the team's) or the next one comes due.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use weft_adapter_postgres::without_a_place;
use weft_application::{AppKeys, JobsError};
use weft_contracts::{
    AssignedDelivery, Deliveries, DeliveryClaim, DeliveryReport, ErrorCode, MOST_DELIVERING,
};
use weft_domain::{
    BackgroundJob, BackgroundJobId, DELIVERY_LEASE, Outcome, ProjectId, ProjectSlug, production_host,
};
use weft_ports::BackgroundJobStore;

use super::agent::unavailable;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::changes::{HeldFor, held_for};
use crate::state::{AppState, Stores};

/// The least a held claim waits before looking again, so a job that is due and not handed out here, as another server's
/// claim has it, is never looked for in a loop.
const LEAST_WAIT: Duration = Duration::from_secs(1);

/// The two routes, merged into the agent API's under its key check.
pub(super) fn routes<S: Stores>() -> axum::Router<AppState<S>> {
    axum::Router::new()
        .route("/v1/agent/deliveries/claim", axum::routing::post(claim::<S>))
        .route("/v1/agent/deliveries/{id}/report", axum::routing::post(report::<S>))
}

async fn claim<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<DeliveryClaim>, JsonRejection>,
) -> Result<Json<Deliveries>, Failure> {
    let Json(claim) = body?;
    let server = agent.as_server(&claim.server)?;
    let most = claim.most.min(MOST_DELIVERING);
    // Subscribed before anything is read, so a job queued in between still wakes the claim.
    let asked = state.clock.now();
    let hold = claim.wait_seconds.map(|seconds| held_for(&server, HeldFor::Deliveries, seconds, asked));
    let mut held = hold.map(|hold| state.changes.hold(&agent.team, &server, HeldFor::Deliveries, hold));
    loop {
        let look = S::delivery_look(&state, &agent.team, &server).await.map_err(unavailable)?;
        let now = state.clock.now();
        let may_find = most > 0 && look.due(now);
        let here: BTreeMap<ProjectId, ProjectSlug> =
            look.projects.into_iter().map(|project| (project.id, project.name)).collect();
        let claimed = if may_find {
            let projects: Vec<ProjectId> = here.keys().cloned().collect();
            state.background_jobs.claim(&projects, &server, now, most).await.map_err(JobsError::from)?
        } else {
            Vec::new()
        };
        let on = claimed.is_empty() && most > 0 && !state.changes.closing();
        let Some(hold) = held.take().filter(|_| on) else {
            let projects = claimed.iter().map(|job| &job.project).collect();
            let with =
                super::app_key::delivered_with(&state, &agent.team, (&here, &look.serves), projects).await?;
            let deliveries = claimed.iter().filter_map(|job| assigned(&state, &here, &with, job)).collect();
            return Ok(Json(Deliveries { deliveries }));
        };
        let due = look.next.map(|due| {
            let wait = Duration::from_millis(due.as_millis().saturating_sub(now.as_millis())).max(LEAST_WAIT);
            tokio::time::Instant::now() + wait
        });
        // A change of the team's, or the next job came due: look again.
        held = without_a_place(hold.again(due)).await;
        if held.is_none() {
            return Ok(Json(Deliveries::default()));
        }
    }
}

async fn report<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
    body: Result<Json<DeliveryReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let server = agent.as_server(&report.server)?;
    let job = BackgroundJobId::parse(&id)
        .map_err(|_| Failure::new(ErrorCode::NotFound, format!("no background job {id}")))?;
    let outcome = match (report.status, report.why) {
        (Some(status), _) => Outcome::Answered(status),
        (None, why) => Outcome::Unanswered(why.map_or_else(|| "no answer".to_owned(), String::from)),
    };
    let now = state.clock.now();
    let job = state
        .background_jobs
        .report(&job, &server, report.attempt, outcome, now)
        .await
        .map_err(JobsError::from)?;
    // A failed attempt is due again after its backoff: held claims look again for when.
    state.changes.announce(Some(&agent.team)).await;
    Ok(Json(serde_json::json!({ "state": job.delivery.state.word() })))
}

/// A claimed job as the agent delivers it: to production's host, with the key its production was given, under the
/// key that was signed with while the secret key changes (`with`).
fn assigned<S: Stores>(
    state: &AppState<S>,
    here: &BTreeMap<ProjectId, ProjectSlug>,
    with: &BTreeMap<ProjectId, super::app_key::DeliveredWith>,
    job: &BackgroundJob,
) -> Option<AssignedDelivery> {
    let name = here.get(&job.project)?;
    let with = with.get(&job.project)?;
    let key = &with.key;
    let auth = with.under.as_ref().unwrap_or(&state.app_keys);
    Some(AssignedDelivery {
        job: job.id.to_string(),
        project: name.to_string(),
        host: production_host(name, &weft_domain::project_scope(&job.project), &state.domains.platform),
        path: job.path.as_str().to_owned(),
        payload: job.payload.clone(),
        attempt: job.delivery.attempts,
        key: AppKeys { auth: auth.as_ref() }.issue(key),
        lease_seconds: DELIVERY_LEASE.as_secs(),
    })
}
