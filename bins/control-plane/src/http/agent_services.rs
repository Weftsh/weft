//! A team's services as their own server hears of them (decision 2051): what it is to run, with the passwords that takes,
//! and what it is to remove (`GET /v1/agent/services`); and what it says of them (`POST /v1/agent/services`).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Query, State};
use weft_application::{SaidOfService, ServiceToRun};
use weft_contracts::{
    AgentService, AgentServices, RoutesFor, ServiceCheck, ServiceLimits, ServiceState, ServicesReport,
    StartStep,
};
use weft_domain::marketplace::{HealthCheck, ServiceChange};
use weft_domain::{AppLimits, ServiceId};

use super::agent_caller::AgentCaller;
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
        work: None,
        cannot_start: one.cannot_start().map(Into::into),
    }
}

/// Keeps what a server says of its services, the last word on each, and counts those on one of its own. An id that is none
/// and a state from a newer agent are passed over, as is how a backup or a restore ended, which nothing hands out yet.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<ServicesReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let server = agent.speaking_for(&state, &report.server).await?;
    let words = report
        .services
        .into_iter()
        .filter_map(|said| Some((ServiceId::parse(&said.id).ok()?, word(said.state)?)));
    let kept = state.marketplace().heard(&agent.team, &server, words.collect::<BTreeMap<_, _>>()).await?;
    Ok(Json(serde_json::json!({ "kept": kept })))
}

fn word(state: ServiceState) -> Option<SaidOfService> {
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

#[cfg(test)]
#[path = "agent_services_tests.rs"]
mod tests;
