//! The agent API (`weft_contracts::AGENT_ROUTES`): claim a job, renew its lease, report how it went.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use std::time::Duration;

use weft_application::{BuildError, Ended, MoveStep};
use weft_contracts::{AgentHello, AssignedJob, Claimed, ErrorCode, MAX_HOLD_SECONDS, MoveReached, Report};
use weft_domain::{
    BuildEnd, DeployUrls, EnvTarget, JobId, JobKind, LeaseError, OurDomains, Project, RevisionId,
    RevisionStatus, ServerId, TeamId, previous_commit,
};
use weft_ports::{JobQueue, JobQueueError, ServerStore};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::routing_table;
use crate::changes::HeldFor;
use crate::state::{AppState, Stores};

/// The next job for the agent's server. A claim that may be held (`wait_seconds`, decision 0043) and finds
/// nothing to do, with the agent's routing table still current, waits for a change of its team and looks again,
/// until the hold runs out or the server's next claim takes its place. It subscribes before it reads anything
/// (`specs/tla/HeldClaim.tla`).
pub(super) async fn claim<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<AgentHello>, JsonRejection>,
) -> Result<Json<Claimed>, Failure> {
    let Json(hello) = body?;
    let server = agent.as_server(&hello.server)?;
    if let Some(why) = &hello.routes_unread {
        return only_a_release(&state, &agent.team, &server, &hello, why).await.map(Json);
    }
    let hold = hello.wait_seconds.map(|seconds| Duration::from_secs(seconds.min(MAX_HOLD_SECONDS)));
    let mut held = hold.map(|hold| state.changes.hold(&agent.team, &server, HeldFor::Work, hold));
    heartbeat(&state, &agent.team, &server, &hello).await?;
    take_moves(&state, &agent.team, &server, &hello).await?;
    // Moving the agent comes before any work: it is told with no job, so it is idle when it acts (decision 0069).
    if let Some(update) = super::agent_updates::update_for(&state, &agent.team, &server, &hello).await {
        return Ok(Json(Claimed { job: None, changed: false, update: Some(update) }));
    }
    rebuild_missing(&state, &agent.team, &server, &hello).await?;
    // A team with its own bucket may build on its build servers and hand the builds over in it (decision 0094).
    let bucket = state.storage(&agent.team).connection().await?.is_some();
    // A hold ends on the control plane's clock too, so time that passes in one step (a test's clock) ends it as soon
    // as anything wakes the claim: the server calls in again, and is seen since.
    let due = hold.map(|hold| state.clock.now().plus(hold));
    let answer = |job, changed| Ok(Json(Claimed { job, changed, update: None }));
    loop {
        if let Some(job) = claim_one(&state, &agent.team, &server, &hello, bucket).await? {
            return answer(Some(job), false);
        }
        let on = !state.changes.closing() && due.is_some_and(|due| state.clock.now() < due);
        let Some(hold) = held.take().filter(|_| on) else { return answer(None, false) };
        let current = routing_table::table_for(&state, &agent.team, Some(&server)).await?;
        if hello.routes.as_deref() != Some(routing_table::tagged(&state, &current).1.as_str()) {
            return answer(None, true);
        }
        // Something of the team changed: look again (it may be another server's, which leaves this one waiting).
        held = hold.again(None).await;
        if held.is_none() {
            return answer(None, false);
        }
    }
}

/// What an agent that cannot take its routing table is told, for `why`: to take a release, or go back from one, and
/// nothing else. It could put no build live, so it is given none; and its call is no heartbeat, so its server goes on
/// reading offline, as one whose agent claimed nothing did: its team is told, its apps serve on by the last table, and
/// nothing new is placed there. Only an agent past its trial says this, so none is taken for healthy by it.
async fn only_a_release<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
    why: &str,
) -> Result<Claimed, Failure> {
    tracing::warn!(%server, %team, version = hello.version.as_deref(), %why, "an agent did not take its routing table");
    // A server is the team's whose agent first called for it, which a heartbeat checks.
    let ours = state.servers.list(team).await.map_err(unavailable)?.iter().any(|record| &record.id == server);
    let update = if ours { super::agent_updates::update_for(state, team, server, hello).await } else { None };
    Ok(Claimed { job: None, changed: false, update })
}

/// One of the team's builds for `server`, with its variables and those Weft gives every app, if there is one to
/// hand it; or a run, to an agent that says it `runs` them (decision 0083), which takes the variables its server kept. A
/// prebuild (decision 0094) goes with the same variables as the deploy it builds ahead; one queued as this server
/// asked wakes the team's held claims, a build server's among them. A build that asks what the agent is too old to know
/// fails: left out without a word, it would put another app of the repository live.
async fn claim_one<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
    bucket: bool,
) -> Result<Option<AssignedJob>, Failure> {
    let projects: std::collections::BTreeMap<_, _> =
        state.projects().list(team).await?.into_iter().map(|p| (p.id.clone(), p)).collect();
    let ids: Vec<_> = projects.keys().cloned().collect();
    let claim = state.builds().claim_for(server, team, bucket, &ids, hello.runs).await?;
    crate::hooks::found_ended(state, claim.ended).await;
    if claim.queued_ahead {
        state.changes.announce(Some(team)).await;
    }
    let Some(job) = claim.job else {
        return Ok(None);
    };
    let lease_seconds = state.build_policy.lease.as_secs();
    // Production's or a preview's variables, as the deploy was made (decision 0065).
    let JobKind::Build { project, revision, repo, branch, environment, again, .. } = &job.kind else {
        return Ok(Some(AssignedJob::of(&job, lease_seconds, std::collections::BTreeMap::new())));
    };
    let target = *environment;
    let mut env = match state.env_vars().values_for_build(project, target).await {
        Ok(env) => env,
        Err(error) => {
            // A build without its variables would go live misconfigured: it fails, saying which one.
            return refused(state, team, server, &job, error.to_string()).await;
        }
    };
    // And the app's own key, where the API is and its project's name (decision 0057).
    if let Some(found) = projects.get(project) {
        super::app_key::give(state, (team, &found.name), (project, revision), target, &mut env).await?;
    }
    // A private repository is read with a token for it alone, from the team's own installation (decision 0045).
    let token = super::github_app::token_for_build(state, team, project, revision.as_str(), repo).await;
    // A rebuild runs on the Node and package manager its first build ran on (decision 0090).
    let ran = match again {
        Some(_) => state.deployments().get(project, revision).await?.and_then(|r| r.running?.toolchain),
        None => None,
    };
    // A deploy from a folder is fetched from where it was sent, in place of a clone (decision 0096).
    let folder = super::uploads::archive_for(state, team, project, revision).await?;
    // The project's own build settings as they are now, as its variables are (decision 0098).
    let settings = projects.get(project).map(|found| found.build.clone()).unwrap_or_default();
    // Where it is reached, what its branch last went live with and what GitHub said of it, as Vercel tells a deploy
    // (decisions 0139 and 0142).
    let told = match projects.get(project) {
        Some(found) => told(state, found, branch, revision).await?,
        None => Told::default(),
    };
    // And the team's projects its deploy file may name as related, as Vercel tells a deploy of them (decision 0167).
    let related = match projects.get(project) {
        Some(found) => super::related::related(state, found, &projects, branch).await?,
        None => Vec::new(),
    };
    let worker_only = projects.get(project).is_some_and(|found| found.worker_only);
    let assigned = AssignedJob::of(&job, lease_seconds, env).with_token(token).on_toolchain(ran);
    let assigned = assigned.after_a_prebuild(claim.built_ahead);
    let assigned =
        assigned.of_folder(folder).with_build(settings).with_worker_only(worker_only).with_related(related);
    if let Some(why) = assigned.work.too_new_for(hello) {
        return refused(state, team, server, &job, why).await;
    }
    if let Some(found) = projects.get(project).filter(|_| job.kind.is_deploy()) {
        crate::hooks::deploy_started(state, found, revision.as_str(), branch, target.as_str()).await;
    }
    Ok(Some(assigned.reached_at(told.urls, told.previous).with_github(told.github)))
}

/// `job`, claimed by `server` and not handed to it, for `why`: it ends as one its agent reports failed.
async fn refused<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    job: &weft_domain::Job,
    why: String,
) -> Result<Option<AssignedJob>, Failure> {
    let failed = BuildEnd::Failed(why.clone());
    let revision = state.builds().report(&job.id, server, failed, Vec::new(), None, None).await?;
    if job.kind.is_deploy() || job.kind.is_ahead() {
        crate::hooks::deploys_ended(state, Ended::of(job, revision.clone())).await;
    }
    move_failed(state, team, server, &job.id, &revision, &why).await?;
    Ok(None)
}

/// What a deploy is told of itself beside its variables.
#[derive(Default)]
struct Told {
    urls: Option<DeployUrls>,
    previous: Option<String>,
    github: Option<weft_domain::GitHubIds>,
}

/// Where a deploy of `branch` of `project` is reached, the commit that branch last went live with before `revision`,
/// and what GitHub said of `revision`.
async fn told<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    branch: &str,
    revision: &RevisionId,
) -> Result<Told, Failure> {
    let domains = state.custom_domains().list(project).await?;
    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let urls = DeployUrls::of(&project.name, &project.id, branch, &domains, ours);
    let revisions = state.deployments().list(&project.id).await?;
    let github = revisions.revisions.iter().find(|r| &r.id == revision).and_then(|r| r.github.clone());
    Ok(Told { urls: Some(urls), previous: previous_commit(&revisions.revisions, branch, revision), github })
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
        let project = projects.iter().find(|p| p.id.as_str() == missing.project.as_str());
        let revision = weft_domain::RevisionId::parse(&missing.revision);
        if let (Some(project), Ok(revision)) = (project, revision) {
            state.builds().rebuild(&projects, project, &revision, server, folder).await?;
        }
    }
    Ok(())
}

/// What the agent says of the moves its routing table shows it (decision 0071), said again with every claim until
/// the table moves on: a step already taken is refused quietly, and one taken moves routing tables, so the team's
/// held claims look again.
async fn take_moves<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let mut moved = false;
    for report in hello.moves.iter().take(MOST_MOVES) {
        let Ok(id) = weft_domain::MoveId::parse(&report.id) else { continue };
        let step = match report.reached {
            MoveReached::Staged => MoveStep::Staged,
            MoveReached::Stopped => MoveStep::Stopped,
            MoveReached::Running => MoveStep::Running,
            MoveReached::Unknown => continue,
        };
        moved |= state.moving(team).report(server, &id, step).await?;
    }
    if moved {
        state.changes.announce(Some(team)).await;
    }
    Ok(())
}

/// The most move reports one claim is read for: a server takes part in a few moves at once at most.
const MOST_MOVES: usize = 16;

/// Every claim is a heartbeat, and every renewal of a job's lease: it is how the control plane knows the server is
/// there, and an agent busy with a long build claims nothing until it ends. A server's first one is the funnel's
/// `server_connected` (decision 0028), looked for only when analytics are on.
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
    let report = crate::agent_report::report(hello);
    // A server is the team's whose agent first called for it: another team's agent naming it is turned away.
    if !state.servers().heartbeat(server, team, &report).await.map_err(unavailable)? {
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
    let server = agent.as_server(&hello.server)?;
    heartbeat(&state, &agent.team, &server, &hello).await?;
    // It claims nothing while the job runs, so this is how it says how far a move has got (decision 0071).
    take_moves(&state, &agent.team, &server, &hello).await?;
    let id = job(&id)?;
    let renewed = state.builds().renew(&id, &server).await;
    if let Err(BuildError::Queue(JobQueueError::Lease(LeaseError::TimeLimit))) = &renewed {
        crate::hooks::build_ended(&state, &id).await;
    }
    renewed?;
    Ok(Json(serde_json::json!({ "renewed": true })))
}

pub(super) async fn report<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
    body: Result<Json<Report>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let (job, server) = (job(&id)?, agent.as_server(&report.server)?);
    // A run's report says how its command ended, and changes no deployment (decision 0083).
    let found = state.jobs.get(&job).await.map_err(unavailable)?;
    if found.as_ref().is_some_and(|found| found.kind.is_run()) {
        return super::runs::report(&state, &job, &server, report).await;
    }
    // A prebuild that failed ends its deploy, whose own job may never be reported (decision 0094).
    let deploy = found.filter(|found| found.kind.is_deploy() || found.kind.is_ahead());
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
    let (commit, message) = (report.commit.map(String::from), report.commit_message.map(String::from));
    let revision = state.builds().report(&job, &server, end, warnings, commit, message).await?;
    match &deploy {
        Some(deploy) => crate::hooks::deploys_ended(&state, Ended::of(deploy, revision.clone())).await,
        None => deploy_over(&state, &agent.team, &revision).await,
    }
    // What a ready build runs, for a person to see (decision 0080): the report was its lease holder's, or refused.
    if let Some(running) = report.running {
        state.deployments().describe(&revision.project, &revision.id, running).await?;
    }
    if let Some(why) = failed {
        move_failed(&state, &agent.team, &server, &job, &revision, &why).await?;
    }
    // A build that went live moves routing tables: the team's held claims look again (decision 0043).
    state.changes.announce(Some(&agent.team)).await;
    if revision.status == RevisionStatus::Ready && revision.environment == EnvTarget::Production {
        live_url_event(&state, &agent.team, &revision).await;
    }
    Ok(Json(serde_json::json!({ "revision": revision.id.to_string() })))
}

/// What follows a deployment's end: a deploy's folder goes once its build has ended (decision 0096; a prebuild's report
/// ends nothing), and the pull requests of its branch are told.
pub(crate) async fn deploy_over<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    revision: &weft_domain::Revision,
) {
    if revision.status != RevisionStatus::Building {
        super::uploads::ended(state, team, &revision.project, &revision.id).await;
    }
    state.tell_pull_requests(&revision.project, &revision.branch);
}

/// A rebuild of `revision` that failed on a server an app it runs as was moving to is that move's stage failing
/// (decision 0071): the move is cancelled and the app stays where it was.
async fn move_failed<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    job: &JobId,
    revision: &weft_domain::Revision,
    why: &str,
) -> Result<(), Failure> {
    let Some(job) = state.jobs.get(job).await.map_err(unavailable)? else { return Ok(()) };
    let JobKind::Build { project, again: Some(again), .. } = &job.kind else { return Ok(()) };
    let apps = state.deployments().runs_as(revision).await?;
    if &again.server == server && state.moving(team).stage_failed(server, project, &apps, why).await? {
        state.changes.announce(Some(team)).await;
    }
    Ok(())
}

/// The funnel's last step (decision 0028): production went live, the project's first time or again.
async fn live_url_event<S: Stores>(state: &AppState<S>, team: &TeamId, revision: &weft_domain::Revision) {
    if state.analytics.is_none() {
        return;
    }
    let Ok(list) = state.deployments().list(&revision.project).await else { return };
    let live = |r: &&weft_domain::Revision| {
        r.environment == EnvTarget::Production && r.status == RevisionStatus::Ready
    };
    let first = list.revisions.iter().filter(live).count() == 1;
    let properties = std::collections::BTreeMap::from([
        ("project".to_owned(), revision.project.to_string()),
        ("first".to_owned(), first.to_string()),
    ]);
    state.capture(team, weft_domain::funnel::LIVE_URL, properties);
}

/// The most warnings one build records.
const MAX_WARNINGS: usize = 50;

pub(super) fn unavailable(error: impl std::fmt::Display) -> Failure {
    Failure::new(ErrorCode::Unavailable, error.to_string())
}

fn job(id: &str) -> Result<JobId, Failure> {
    JobId::parse(id).map_err(|_| Failure::new(ErrorCode::NotFound, format!("no job {id}")))
}
