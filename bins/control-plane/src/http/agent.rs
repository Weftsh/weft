//! The agent API (`weft_contracts::AGENT_ROUTES`): claim a job, renew its lease, report how it went.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};

use weft_adapter_postgres::{JobDetails, without_a_place};
use weft_application::{BuildError, Claim, ClaimFailed, Ended, MoveStep};
use weft_contracts::{AgentHello, AssignedJob, Claimed, ErrorCode, LinesFrom, MoveReached};
use weft_domain::{
    BuildEnd, DeployUrls, EnvTarget, JobId, JobKind, LeaseError, OurDomains, Project, ProjectId, RevisionId,
    ServerId, ServerReach, TeamId, previous_commit,
};
use weft_ports::{Heartbeat, JobQueueError, ServerStore};

use super::agent_caller::AgentCaller;
use super::agent_report::move_failed;
use super::anything_here::{Here, anything_here};
use super::failure::Failure;
use super::related::{domains_of, related};
use super::routing_read::TeamReading;
use super::routing_table;
use crate::changes::{HeldFor, held_for};
use crate::state::{AppState, Stores};

/// What the agent's server is to do next, and whether it is to send Weft's own lines as it does (decision 0262): read
/// last, so a claim that was held says how the switch stands now.
pub(super) async fn claim<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<AgentHello>, JsonRejection>,
) -> Result<Json<Claimed>, Failure> {
    let Json(hello) = body?;
    let server = agent.as_server(&hello.server)?;
    let next = match &hello.routes_unread {
        Some(why) => only_a_release(&state, &agent.team, &server, &hello, why).await?,
        None => next_for(&state, &agent.team, &server, &hello).await?,
    };
    Ok(Json(Claimed { lines_from: lines_from(&state, &agent.team, &server).await, ..next }))
}

/// From which level `team`'s `server` is to send Weft's own lines: `None`, which is none, while it is off or the control
/// plane does not send its own. The switch failing to answer never stops a claim, which may have a job to hand out.
async fn lines_from<S: Stores>(state: &AppState<S>, team: &TeamId, server: &ServerId) -> Option<LinesFrom> {
    let level = LinesFrom::level(state.server_lines.as_ref()?.level())?;
    match state.servers.sending_lines(team).await {
        Ok(on) => on.contains(server).then_some(level),
        Err(error) => {
            tracing::warn!(%server, %error, "could not read whether a server sends Weft's own lines");
            None
        }
    }
}

/// The next job for the agent's server. A claim that may be held (`wait_seconds`, decision 0043) and finds
/// nothing to do, with the agent's routing table still current, waits for a change of its team and looks again,
/// until the hold runs out or the server's next claim takes its place. It subscribes before it reads anything
/// (`specs/tla/HeldClaim.tla`). Each look is one statement, and nearly always finds that there is nothing to claim;
/// while a build waits, up to three more say whether it may be this server's, and what they read is what the claim
/// chooses by (`anything_here`).
async fn next_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<Claimed, Failure> {
    let asked = state.clock.now();
    let hold = hello.wait_seconds.map(|seconds| held_for(server, HeldFor::Work, seconds, asked));
    let mut held = hold.map(|hold| state.changes.hold(team, server, HeldFor::Work, hold));
    heartbeat(state, team, server, hello).await?;
    take_moves(state, team, server, hello).await?;
    // Moving the agent comes before any work: it is told with no job, so it is idle when it acts (decision 0069).
    if let Some(update) = super::agent_updates::update_for(state, team, server, hello).await {
        return Ok(Claimed { job: None, changed: false, update: Some(update), lines_from: None });
    }
    rebuild_missing(state, team, server, hello).await?;
    // A hold ends on the control plane's clock too, so time that passes in one step (a test's clock) ends it as soon
    // as anything wakes the claim: the server calls in again, and is seen since.
    let due = hold.map(|hold| state.clock.now().plus(hold));
    let answer = |job, changed| Ok(Claimed { job, changed, update: None, lines_from: None });
    loop {
        let (mut read, queue) = TeamReading::look(state, team).await?;
        // While a build waits that this server cannot take, which may be long, the claim itself is not gone through.
        let here = match queue.may_give(hello.runs) {
            false => Here::Nothing,
            true if queue.to_carry_on => Here::ToEnd,
            true => anything_here(state, team, server, hello.runs).await?,
        };
        let may_give = !matches!(here, Here::Nothing);
        if let Some(job) = claim_one(state, team, server, hello, queue.bucket, here).await? {
            return answer(Some(job), false);
        }
        let on = !state.changes.closing() && due.is_some_and(|due| state.clock.now() < due);
        let Some(hold) = held.take().filter(|_| on) else { return answer(None, false) };
        if may_give {
            // The claim may have placed an app, or ended a build, since the look.
            read = TeamReading::read(state, team).await?;
        }
        let current = routing_table::table_of(&read, Some(server), state.clock.now());
        if hello.routes.as_deref() != Some(routing_table::tagged(state, &current).1.as_str()) {
            return answer(None, true);
        }
        // Something of the team changed: look again (it may be another server's, which leaves this one waiting).
        held = without_a_place(hold.again(None)).await;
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
    Ok(Claimed { job: None, changed: false, update, lines_from: None })
}

/// One of the team's builds for `server`, with its variables and those Weft gives every app, if there is one to
/// hand it; or a run, to an agent that says it `runs` them (decision 0083), which takes the variables its server kept. A
/// prebuild (decision 0094) goes with the same variables as the deploy it builds ahead; one queued as this server
/// asked wakes the team's held claims, a build server's among them, and so does a job handed out while an app with no
/// server waits, which a server with nothing to do may take now (decision 0247), or while another deploy waits for this
/// server, which one with nothing to do may build ahead. A build that asks what the agent is too old to know fails: left
/// out without a word, it would put another app of the repository live. A team with its own `bucket` may build on its build
/// servers and hand the builds over in it (decision 0094). Where the look says what is `here`, that is not read again.
async fn claim_one<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
    bucket: bool,
    here: Here,
) -> Result<Option<AssignedJob>, Failure> {
    let builds = state.builds();
    let (ours, claimed) = match here {
        Here::Nothing => return Ok(None),
        Here::ToEnd => {
            let ours = state.projects().list(team).await?;
            let claimed = builds.claim_for(server, team, bucket, &ours, hello.runs).await;
            (ours, claimed)
        }
        Here::ToHandOut(looked) => {
            let claimed = builds.claim_by_look(server, team, bucket, hello.runs, &looked).await;
            (looked.projects, claimed)
        }
    };
    let mut claim = announced(state, team, claimed).await?;
    crate::hooks::found_ended(state, std::mem::take(&mut claim.ended)).await;
    let Some(job) = claim.job else {
        return Ok(None);
    };
    let projects: std::collections::BTreeMap<_, _> = ours.into_iter().map(|p| (p.id.clone(), p)).collect();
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
    // All the stores hold of it beside its variables, at one moment (decision 0265).
    let ids: Vec<ProjectId> = projects.keys().cloned().collect();
    let details = S::job_details(state, team, (project, revision), &ids).await.map_err(unavailable)?;
    // A rebuild runs on the Node and package manager its first build ran on (decision 0090).
    let first = details.revisions.iter().find(|r| again.is_some() && &r.id == revision);
    let ran = first.and_then(|r| r.running.as_ref()?.toolchain);
    // A deploy from a folder is fetched from where it was sent, in place of a clone (decision 0096).
    let folder = super::uploads::archive_for(state, team, details.folder.as_ref()).await?;
    // The project's own build settings as they are now, as its variables are (decision 0098).
    let settings = projects.get(project).map(|found| found.build.clone()).unwrap_or_default();
    // Where it is reached, what its branch last went live with and what GitHub said of it, as Vercel tells a deploy
    // (decisions 0139 and 0142).
    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let told = projects.get(project).map(|found| told(&details, found, branch, revision, ours));
    let told = told.unwrap_or_default();
    // And the team's projects its deploy file may name as related, as Vercel tells a deploy of them (decision 0167).
    let related = projects.get(project).map(|found| related(&details, found, &projects, branch, ours));
    let related = related.unwrap_or_default();
    let worker_only = projects.get(project).is_some_and(|found| found.worker_only);
    let assigned = AssignedJob::of(&job, lease_seconds, env).with_token(token).on_toolchain(ran);
    let assigned = assigned.after_a_prebuild(claim.built_ahead);
    let assigned =
        assigned.of_folder(folder).with_build(settings).with_worker_only(worker_only).with_related(related);
    if let Some(too_new) = assigned.work.too_new_for(hello) {
        let connection = state.servers.connection(team, server).await.map_err(unavailable)?;
        let why = too_new.why(ServerReach::of(connection.is_some()));
        return refused(state, team, server, &job, why).await;
    }
    // What it is held to on this server, as its routes will say (decision 0257).
    let memory = super::routing_memory::for_job(&details, server, &job.kind, &told.runs_as);
    // Its own build or the one made ahead, whichever is handed out first: the event's name makes it one (decision 0236).
    let begins = job.kind.is_deploy() || job.kind.is_ahead();
    if let Some(found) = projects.get(project).filter(|_| begins) {
        crate::hooks::deploy_started(state, found, revision.as_str(), branch, target.as_str()).await;
    }
    Ok(Some(assigned.with_memory(memory).reached_at(told.urls, told.previous).with_github(told.github)))
}

/// What was `claimed`, its team's other servers told where it left or changed something for them. The spreads it had
/// changed are changed also when it fails after that, and no later claim announces them.
async fn announced<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    claimed: Result<Claim, ClaimFailed>,
) -> Result<Claim, Failure> {
    let others_hear = match &claimed {
        Ok(claim) => {
            claim.queued_ahead || claim.new_app_waits || claim.deploy_waits || !claim.spreads.is_empty()
        }
        Err(failed) => !failed.spreads.is_empty(),
    };
    if others_hear {
        state.changes.announce(Some(team)).await;
    }
    Ok(claimed.map_err(|failed| failed.error)?)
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
    runs_as: Vec<EnvTarget>,
}

/// Where a deploy of `branch` of `project` is reached, the commit that branch last went live with before `revision`,
/// what GitHub said of `revision`, and the apps it runs as.
fn told(
    details: &JobDetails,
    project: &Project,
    branch: &str,
    revision: &RevisionId,
    ours: OurDomains<'_>,
) -> Told {
    let mut urls =
        DeployUrls::of(&project.name, &project.id, branch, &domains_of(details, &project.id), ours);
    let this = details.revisions.iter().find(|r| &r.id == revision);
    if this.is_some_and(|r| r.promoted_from.is_some()) {
        // Its branch's address serves the preview it was made of, never this build (decision 0248).
        urls.branch.clone_from(&urls.production);
    }
    let github = this.and_then(|r| r.github.clone());
    let runs_as = this.map(|r| r.runs_as(details.alias.current()).collect()).unwrap_or_default();
    let previous = previous_commit(&details.revisions, branch, revision);
    Told { urls: Some(urls), previous, github, runs_as }
}

/// Queues a build, for this server alone, of each routed revision it says it has no build for (decision 0036):
/// the claim that follows can hand it out at once. What is not a ready revision of an app placed here is left, and so is
/// one deployed from a folder, unless its team has a bucket and the agent takes its build from there alone.
async fn rebuild_missing<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let Some(folder) = hello.folder.as_deref().filter(|_| !hello.missing.is_empty()) else { return Ok(()) };
    let takes_kept = hello.takes_folders && state.storage(team).connection().await?.is_some();
    let projects = state.projects().list(team).await?;
    let named = hello.missing.iter().take(weft_application::rebuilds::MOST_AT_ONCE).filter_map(|missing| {
        let project = weft_domain::ProjectId::parse(&missing.project).ok()?;
        Some((project, weft_domain::RevisionId::parse(&missing.revision).ok()?))
    });
    let named: Vec<_> = named.collect();
    state.builds().rebuild_named(&projects, &named, server, folder, takes_kept).await?;
    Ok(())
}

/// What the agent says of the moves its routing table shows it (decision 0071), said again with every claim until
/// the table moves on: a step already taken is passed over, and one taken moves routing tables, so the team's
/// held claims look again.
async fn take_moves<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let said = hello.moves.iter().take(MOST_MOVES).filter_map(|report| {
        let step = match report.reached {
            MoveReached::Staged => MoveStep::Staged,
            MoveReached::Stopped => MoveStep::Stopped,
            MoveReached::Running => MoveStep::Running,
            MoveReached::Unknown => return None,
        };
        Some((weft_domain::MoveId::parse(&report.id).ok()?, step))
    });
    let said: Vec<_> = said.collect();
    if state.moving(team).reported(server, &said).await? {
        state.changes.announce(Some(team)).await;
    }
    Ok(())
}

/// The most move reports one claim is read for: a server takes part in a few moves at once at most.
const MOST_MOVES: usize = 16;

/// Every claim is a heartbeat, and every renewal of a job's lease: it is how the control plane knows the server is
/// there, and an agent busy with a long build claims nothing until it ends. Between two claims its reports say so too
/// (`agent_caller::SIGNS_OF_ITS_SERVER`, decision 1416). A server's first one is the funnel's
/// `server_connected` (decision 0028), which the write itself says it was (`specs/tla/FirstCall.tla`).
async fn heartbeat<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    hello: &AgentHello,
) -> Result<(), Failure> {
    let report = crate::agent_report::report(hello);
    match state.servers().heartbeat(server, team, &report).await.map_err(unavailable)? {
        Heartbeat::Again => {}
        Heartbeat::First => {
            let properties = std::collections::BTreeMap::from([("server".to_owned(), server.into())]);
            state.capture(team, weft_domain::funnel::SERVER_CONNECTED, properties);
        }
        // A server is the team's whose agent first called for it: another team's agent naming it is turned away.
        Heartbeat::AnotherTeams => {
            let why = format!("{server} is another team's server: this agent cannot act for it");
            return Err(Failure::new(ErrorCode::Forbidden, why));
        }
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

pub(super) fn unavailable(error: impl std::fmt::Display) -> Failure {
    Failure::new(ErrorCode::Unavailable, error.to_string())
}

pub(super) fn job(id: &str) -> Result<JobId, Failure> {
    JobId::parse(id).map_err(|_| Failure::new(ErrorCode::NotFound, format!("no job {id}")))
}
