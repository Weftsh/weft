//! The agent API (`weft_contracts::AGENT_ROUTES`): claim a job, renew its lease, report how it went.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use weft_contracts::{
    AgentHello, AssignedJob, BypassDigest, Claimed, ErrorCode, HostRoute, PreviewSignIn, ProjectAccess,
    Report, RouteEnvironment, RoutesFor, RoutingTable,
};
use weft_domain::{
    BranchLabel, EnvTarget, JobId, JobKind, RevisionStatus, ServerId, TeamId, preview_host, production_host,
};

use weft_ports::{BypassStore, DomainStore, ServerStore};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, PRODUCTION_BRANCH, Stores};

pub(super) async fn claim<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<AgentHello>, JsonRejection>,
) -> Result<Json<Claimed>, Failure> {
    let Json(hello) = body?;
    let server = agent.as_server(&hello.server)?;
    heartbeat(&state, &agent.team, &server, &hello).await?;
    let ours: std::collections::BTreeSet<_> =
        state.projects().list(&agent.team).await?.into_iter().map(|p| p.id).collect();
    rebuild_missing(&state, &agent.team, &server, &hello).await?;
    let claimed = state.builds().claim(&server, &agent.team, |project| ours.contains(project)).await?;
    let Some(job) = claimed else { return Ok(Json(Claimed { job: None })) };
    let JobKind::Build { project, branch, .. } = &job.kind;
    let target = EnvTarget::for_branch(branch, PRODUCTION_BRANCH);
    let env = match state.env_vars().values(project, target).await {
        Ok(env) => env,
        Err(error) => {
            // A build without its variables would go live misconfigured: it fails, saying which one.
            state.builds().report(&job.id, &server, Err(error.to_string()), Vec::new(), None).await?;
            return Ok(Json(Claimed { job: None }));
        }
    };
    let lease_seconds = state.build_policy.lease.as_secs();
    Ok(Json(Claimed { job: Some(AssignedJob::of(&job, lease_seconds, env, PRODUCTION_BRANCH)) }))
}

/// Queues a build, for this server alone, of each routed revision it says it has no build for (decision 0036):
/// the claim that follows can hand it out at once. What is not a ready revision of an app placed here is left.
async fn rebuild_missing<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let Some(folder) = hello.folder.as_deref().filter(|_| !hello.missing.is_empty()) else { return Ok(()) };
    let projects = state.projects().list(team).await?;
    for missing in hello.missing.iter().take(weft_application::rebuilds::MOST_AT_ONCE) {
        let project = projects.iter().find(|p| p.id.as_str() == missing.project);
        let revision = weft_domain::RevisionId::parse(&missing.revision);
        if let (Some(project), Ok(revision)) = (project, revision) {
            state.builds().rebuild(project, &revision, server, folder).await?;
        }
    }
    Ok(())
}

/// Every claim is a heartbeat: it is how the control plane knows the server is there. A server's first one is
/// the funnel's `server_connected` (decision 0028), looked for only when analytics are on.
async fn heartbeat<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let new = match state.analytics {
        Some(_) => !state.servers.list(team).await.map_err(unavailable)?.iter().any(|r| &r.id == server),
        None => false,
    };
    let version = hello.version.as_deref().unwrap_or("unknown");
    // A server is the team's whose agent first called for it: another team's agent naming it is turned away.
    if !state.servers().heartbeat(server, team, version, hello.memory_mb).await.map_err(unavailable)? {
        let why = format!("{server} is another team's server: this agent cannot act for it");
        return Err(Failure::new(weft_contracts::ErrorCode::Forbidden, why));
    }
    if new {
        let properties = std::collections::BTreeMap::from([("server".to_owned(), server.to_string())]);
        state.capture(team, weft_domain::funnel::SERVER_CONNECTED, properties);
    }
    Ok(())
}

pub(super) async fn renew<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
    body: Result<Json<AgentHello>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(hello) = body?;
    state.builds().renew(&job(&id)?, &agent.as_server(&hello.server)?).await?;
    Ok(Json(serde_json::json!({ "renewed": true })))
}

pub(super) async fn report<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
    body: Result<Json<Report>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let outcome = if report.succeeded {
        Ok(())
    } else {
        Err(report.detail.unwrap_or_else(|| "the build failed".into()))
    };
    // A report is small: a misbehaving agent cannot fill the store with warnings.
    let warnings: Vec<String> =
        report.warnings.into_iter().take(MAX_WARNINGS).map(|w| w.chars().take(500).collect()).collect();
    let (job, server) = (job(&id)?, agent.as_server(&report.server)?);
    let revision = state.builds().report(&job, &server, outcome, warnings, report.commit).await?;
    state.tell_pull_requests(&revision.project, &revision.branch);
    if revision.status == RevisionStatus::Ready && revision.branch == PRODUCTION_BRANCH {
        live_url_event(&state, &agent.team, &revision).await;
    }
    Ok(Json(serde_json::json!({ "revision": revision.id.to_string() })))
}

/// The funnel's last step (decision 0028): production went live, the project's first time or again.
async fn live_url_event<S: Stores>(state: &AppState<S>, team: &TeamId, revision: &weft_domain::Revision) {
    if state.analytics.is_none() {
        return;
    }
    let Ok(list) = state.deployments().list(&revision.project).await else { return };
    let live =
        |r: &&weft_domain::Revision| r.branch == PRODUCTION_BRANCH && r.status == RevisionStatus::Ready;
    let first = list.revisions.iter().filter(live).count() == 1;
    let properties = std::collections::BTreeMap::from([
        ("project".to_owned(), revision.project.to_string()),
        ("first".to_owned(), first.to_string()),
    ]);
    state.capture(team, weft_domain::funnel::LIVE_URL, properties);
}

/// Production for every project, on its own host and every custom domain, and the newest ready build of
/// each branch as its preview. A server asking gets only the apps placed on it, and those placed nowhere
/// yet (deployed before placement, decision 0024).
pub(super) async fn routes<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Query(asking): Query<RoutesFor>,
) -> Result<Json<RoutingTable>, Failure> {
    let asking = agent.asking_as(asking.server.as_deref())?;
    let placements = state.servers.placements().await.map_err(unavailable)?;
    let serves = |project: &weft_domain::ProjectId, environment: EnvTarget| {
        let Some(asking) = &asking else { return true };
        placements
            .iter()
            .find(|p| &p.project == project && p.environment == environment)
            .is_none_or(|p| &p.server == asking)
    };
    let mut routes = Vec::new();
    let mut live_of = std::collections::BTreeMap::new();
    let mut access = Vec::new();
    for project in state.projects().list(&agent.team).await? {
        if project.access != weft_domain::AccessPolicy::default() {
            access.push(ProjectAccess {
                project: project.id.to_string(),
                allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
                protect_production: project.access.protect_production,
            });
        }
        let list = state.deployments().list(&project.id).await?;
        if let Some(live) = list.production.as_ref().filter(|_| serves(&project.id, EnvTarget::Production)) {
            routes.push(HostRoute {
                host: production_host(&project.name, &state.domains.platform),
                project: project.id.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds: None,
            });
            live_of.insert(project.id.clone(), live.clone());
        }
        let mut seen = std::collections::BTreeSet::new();
        let previews = serves(&project.id, EnvTarget::Preview);
        for revision in list.revisions.iter().filter(|r| previews && r.status == RevisionStatus::Ready) {
            let label = BranchLabel::from_branch(&revision.branch);
            if seen.insert(label.clone()) {
                routes.push(HostRoute {
                    host: preview_host(&label, &project.name, &state.domains.previews),
                    project: project.id.to_string(),
                    revision: revision.id.to_string(),
                    environment: RouteEnvironment::Preview,
                    freeze_after_seconds: state.freeze_previews_after,
                });
            }
        }
    }
    let domains = state.custom_domains.all().await.map_err(unavailable)?;
    for (domain, project) in domains {
        // A project with nothing in production yet answers nowhere, on its domains as on its own host.
        if let Some(live) = live_of.get(&project) {
            routes.push(HostRoute {
                host: domain.to_string(),
                project: project.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds: None,
            });
        }
    }
    let (bypass, sign_in) = openers(&state, &agent.team).await?;
    let key = Some(state.signer.public_key());
    Ok(Json(RoutingTable { routes, bypass, sign_in, access, key }))
}

/// Who may open a preview besides the project's policy: bypass tokens, and GitHub sign-in when it is set up.
async fn openers<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<(Vec<BypassDigest>, Option<PreviewSignIn>), Failure> {
    let bypass = state
        .bypass_tokens
        .all()
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(|(project, token)| BypassDigest {
            project: project.to_string(),
            digest: token.digest,
            scope: token.scope.as_str().to_owned(),
        })
        .collect();
    let sign_in = match state.github {
        Some(_) => Some(PreviewSignIn {
            url: state.public_url.clone(),
            key: state.signer.public_key(),
            members: state.accounts().members(team).await?.into_iter().map(|m| m.login.to_string()).collect(),
        }),
        None => None,
    };
    Ok((bypass, sign_in))
}

/// The most warnings one build records.
const MAX_WARNINGS: usize = 50;

pub(super) fn unavailable(error: impl std::fmt::Display) -> Failure {
    Failure::new(ErrorCode::Unavailable, error.to_string())
}

fn job(id: &str) -> Result<JobId, Failure> {
    JobId::parse(id).map_err(|_| Failure::new(ErrorCode::NotFound, format!("no job {id}")))
}
