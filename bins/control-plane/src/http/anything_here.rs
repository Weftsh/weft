//! Whether a claim may find anything for its server, or anything to write, while builds of the team wait (decision 0043).
//! It is asked with each look of a held claim, by three reads that write nothing, so that a build nobody can take now does
//! not have every server of its team go through all of a claim every few seconds, and one that this server may take is
//! chosen by what they read (`Builds::claim_by_look`). All three are read after the claim has subscribed to its team's
//! changes (`specs/tla/HeldClaim.tla`).

use std::collections::BTreeSet;

use weft_application::{LookedAt, PlanGate as _, deploy_of};
use weft_domain::{BranchApp, ProjectId, RevisionId, ServerId, TeamId};
use weft_ports::{Clock as _, DeploymentStore as _};

use super::agent::unavailable;
use super::failure::Failure;
use super::project_list::apps_and_jobs;
use crate::state::{AppState, Stores};

/// What a claim may find.
pub(super) enum Here {
    /// Nothing, for sure.
    Nothing,
    /// Something to end first, or it is not known: the claim reads all of it (`Builds::claim_for`).
    ToEnd,
    /// Something to hand out, by what was read.
    ToHandOut(Box<LookedAt>),
}

/// What there may be for a claim of `team`'s `server`, whose agent takes runs or does not (`runs`). A build of what was
/// removed ends with the next claim of any of the team's servers (`specs/tla/PreviewRemovalQueue.tla`), and so does a
/// deploy the plan holds back (decision 0087); one of which that is not known now is the claim's to pass over. A deploy from
/// before its project was stopped ends so too (decision 1829), which costs a project that never was no read. It is
/// `Nothing` only when that is sure: a claim that is not made is a build that waits.
pub(super) async fn anything_here<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    runs: bool,
) -> Result<Here, Failure> {
    let now = state.clock.now();
    let read = S::project_list(state, team, now).await.map_err(unavailable)?;
    let builds = read.waiting.iter().filter(|job| !job.kind.is_run());
    let named: BTreeSet<RevisionId> = builds.map(|job| job.kind.revision().clone()).collect();
    if !named.is_empty() {
        let ours: Vec<ProjectId> = read.projects.iter().map(|project| project.id.clone()).collect();
        if !state.deployments.removed(&ours, &named).await.map_err(unavailable)?.is_empty() {
            return Ok(Here::ToEnd);
        }
    }
    let deploys: Vec<BranchApp> = read.waiting.iter().filter_map(deploy_of).collect();
    if !deploys.is_empty() && !state.plan().held_among(team, &deploys).await.map_err(unavailable)?.is_empty()
    {
        return Ok(Here::ToEnd);
    }
    let (to, queue) = apps_and_jobs(&read, now);
    if to.nothing_for(&queue, read.bucket, server, runs) {
        // A deploy from before a stop ends as any server asks: the one it would be for may be away.
        let passed = state.builds().passed_by_stop(&read.projects, &queue.waiting).await?;
        return Ok(if passed.is_empty() { Here::Nothing } else { Here::ToEnd });
    }
    Ok(Here::ToHandOut(Box::new(LookedAt { projects: read.projects, to, queue })))
}
