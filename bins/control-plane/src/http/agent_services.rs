//! A team's services as their own server hears of them (decision 2051): what it is to run, with the passwords that takes,
//! what it is to remove and which backup or restore is in hand, with its bucket's key (`GET /v1/agent/services`); and what
//! it says of them (`POST /v1/agent/services`).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Query, State};
use weft_application::{GoneByItsLast, SaidOfService, ServiceToRun, WordOnService, WorkDoes, WorkToRun};
use weft_contracts::{
    AgentBucket, AgentService, AgentServices, AssignedServiceWork, EndedServiceWork, RoutesFor, ServiceCheck,
    ServiceLimits, ServiceState, ServiceTask, ServiceWorkEnd, ServicesReport, StartStep,
};
use weft_domain::marketplace::{Dump, HealthCheck, ServiceChange, Sha256Hex, WorkEnd};
use weft_domain::{Activity, AppLimits, ServiceId, ServiceWorkId, TeamId};
use weft_ports::{ActivityStore, Clock};

use super::agent_caller::AgentCaller;
use super::env::redeploy;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The services of the calling server alone, passwords and all: no other server is told of them, its own team's neither.
/// The operator's token says which server asks, and is given none without.
pub(super) async fn to_run<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    asking: Result<Query<RoutesFor>, QueryRejection>,
) -> Result<Json<AgentServices>, Failure> {
    let Query(asking) = asking?;
    let Some(server) = agent.asking_as(asking.server.as_deref())? else {
        return Ok(Json(AgentServices::default()));
    };
    let its_own = state.marketplace().on_server(&agent.team, &server).await?;
    let services = its_own.to_run.iter().map(|one| {
        if let Some(why) = one.cannot_start() {
            let (service, team) = (&one.service.id, &agent.team);
            tracing::warn!(%service, %team, %server, why, "a service cannot be started");
        }
        told(one)
    });
    // ast-grep-ignore: removal-unmarked -- a server reads what it has to remove: this call removes nothing.
    Ok(Json(AgentServices {
        services: services.collect(),
        deleted: its_own.deleted.iter().map(ToString::to_string).collect(),
    }))
}

/// `one` as its server is told of it: the image and the memory are the service's own, and all else its template's. One that
/// cannot be started is named all the same, or its server would stop it where it runs.
fn told(one: &ServiceToRun) -> AgentService {
    let (service, runtime) = (&one.service, one.runtime);
    let limits = runtime.map_or(AppLimits { memory_mb: 0, cpu_millis: 0, pids: 0 }, |runtime| runtime.limits);
    let files = runtime.into_iter().flat_map(|runtime| runtime.files);
    AgentService {
        id: service.id.to_string(),
        name: service.name.to_string(),
        image: service.image.clone().or(runtime.map(|it| it.image.to_owned())).unwrap_or_default(),
        command: runtime.into_iter().flat_map(|it| it.command).map(|word| (*word).to_owned()).collect(),
        variables: one.variables(),
        files: files.map(|file| (file.path.to_owned(), file.contents.to_owned())).collect(),
        data: runtime.map(|runtime| runtime.data.to_owned()).unwrap_or_default(),
        // Never the service's own, which is where its server listens for it.
        port: runtime.map(|runtime| runtime.port).unwrap_or_default(),
        check: match runtime.map(|runtime| &runtime.health) {
            Some(HealthCheck::Tcp { port }) => ServiceCheck::Tcp { port: *port },
            Some(HealthCheck::Http { port, path }) => {
                ServiceCheck::Http { port: *port, path: (*path).to_owned() }
            }
            None => ServiceCheck::Unknown,
        },
        limits: ServiceLimits {
            memory_mb: service.memory_mb.unwrap_or(limits.memory_mb),
            cpu_millis: limits.cpu_millis,
            pids: limits.pids,
        },
        work: one.work.as_ref().map(assigned),
        cannot_start: one.cannot_start().map(Into::into),
    }
}

fn assigned(work: &WorkToRun) -> AssignedServiceWork {
    let place = work.place.clone();
    let said = |dump: &Dump| (dump.bytes, dump.sha256.as_str().to_owned());
    AssignedServiceWork {
        id: work.id.to_string(),
        until: work.until.as_millis(),
        task: match &work.does {
            WorkDoes::BackUp(command) => ServiceTask::BackUp { command: command.clone() },
            WorkDoes::Restore(command, dump) => {
                let (bytes, sha256) = said(dump);
                ServiceTask::Restore { command: command.clone(), bytes, sha256 }
            }
            WorkDoes::StartAnew(backup_at, dump) => {
                let (bytes, sha256) = said(dump);
                ServiceTask::StartAnew { backup_at: (*backup_at).to_owned(), bytes, sha256 }
            }
        },
        object: work.object.clone(),
        bucket: AgentBucket {
            endpoint: place.endpoint,
            region: place.region,
            bucket: place.bucket,
            prefix: place.prefix,
            access_key_id: work.access_key.clone(),
            secret_access_key: work.secret.clone(),
        },
    }
}

/// Keeps what a server says of its services, the last word on each, and counts those on one of its own. An id that is none
/// is passed over, as are a state and an end from a newer agent.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<ServicesReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let server = agent.speaking_for(&state, &report.server).await?;
    let words = report.services.into_iter().filter_map(|said| {
        let word = WordOnService { stands: stands(said.state), ended: said.ended.and_then(ended) };
        let id = ServiceId::parse(&said.id).ok()?;
        (word.stands.is_some() || word.ended.is_some()).then_some((id, word))
    });
    // On the side, so that a server that waits no longer for its answer takes no deploy with it.
    let gone = |gone| crate::loops::aside(deploy_again(state.clone(), agent.team.clone(), gone));
    let words = words.collect::<BTreeMap<_, _>>();
    let heard = state.marketplace().heard(&agent.team, &server, words, &gone).await?;
    // Most words say again how a service stands, which wakes nobody.
    if heard.changed {
        state.changes.announce(Some(&agent.team)).await;
    }
    Ok(Json(serde_json::json!({ "kept": heard.its_own })))
}

/// Deploys again what ran with the variables of a service that went with its last backup (decision 0109). Nobody waits for
/// an answer by then, so the team's activity log has what could not be, with why.
async fn deploy_again<S: Stores>(state: AppState<S>, team: TeamId, gone: GoneByItsLast) {
    for (project, changed) in gone.projects {
        let again = redeploy(&state, &team, &project, &changed, false).await;
        for why in again.kept {
            let entry = Activity {
                team: team.clone(),
                at: state.clock.now(),
                by: "weft".to_owned(),
                what: format!(
                    "did not deploy {} again without the variables of {}",
                    project.name, gone.service
                ),
                why,
                done: false,
            };
            if let Err(error) = state.activity.record(entry).await {
                tracing::error!(%error, project = %project.name, "a deploy that was not made is not in the activity log");
            }
        }
    }
}

fn stands(state: ServiceState) -> Option<SaidOfService> {
    Some(SaidOfService::Stands(match state {
        ServiceState::Starting { step, why } => {
            let step = match step {
                StartStep::FetchingImage => "fetching its image",
                StartStep::Starting | StartStep::Unknown => "starting",
            };
            ServiceChange::Progress(why.map_or_else(|| step.to_owned(), |why| format!("{step}: {why}")))
        }
        ServiceState::Running { port } => ServiceChange::Started { port },
        ServiceState::Stopped { why } => ServiceChange::Stopped(why.to_string()),
        ServiceState::Failed { why } => ServiceChange::Failed(why.to_string()),
        ServiceState::Removed => return Some(SaidOfService::Removed),
        ServiceState::Unknown => return None,
    }))
}

/// A backup is only kept with a size and a SHA-256 to know its dump by: one said to be done without them has failed.
fn ended(work: EndedServiceWork) -> Option<(ServiceWorkId, WorkEnd)> {
    let end = match work.end {
        ServiceWorkEnd::BackedUp { bytes, sha256 } => match Sha256Hex::parse(&sha256) {
            // The store counts no further.
            Some(sha256) if i64::try_from(bytes).is_ok() => WorkEnd::BackedUp(Dump { bytes, sha256 }),
            _ => WorkEnd::Failed("its server said no size and SHA-256 that a dump can have".to_owned()),
        },
        ServiceWorkEnd::Restored => WorkEnd::Restored,
        ServiceWorkEnd::Failed { why } => WorkEnd::Failed(why.to_string()),
        ServiceWorkEnd::Unknown => return None,
    };
    Some((ServiceWorkId::parse(&work.id).ok()?, end))
}

#[cfg(test)]
#[path = "agent_services_tests.rs"]
mod tests;
