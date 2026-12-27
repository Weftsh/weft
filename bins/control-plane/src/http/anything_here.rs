//! Whether a claim may find anything for its server, or anything to write, while builds of the team wait (decision 0043).
//! It is asked with each look of a held claim, by three reads that write nothing, so that a build nobody can take now does
//! not have every server of its team go through all of a claim (`Builds::claim_for`) every few seconds. All three are read
//! after the claim has subscribed to its team's changes (`specs/tla/HeldClaim.tla`).

use std::collections::BTreeSet;

use weft_application::{PlanGate as _, deploy_of};
use weft_domain::{BranchApp, ProjectId, RevisionId, ServerId, TeamId};
use weft_ports::{Clock as _, DeploymentStore as _};

use super::agent::unavailable;
use super::failure::Failure;
use super::project_list::apps_and_jobs;
use crate::state::{AppState, Stores};

/// Whether a claim of `team`'s `server`, whose agent takes runs or does not (`runs`), may be handed something, or may end
/// something as it asks: a build of what was removed ends with the next claim of any of the team's servers
/// (`specs/tla/PreviewRemovalQueue.tla`), and so does a deploy the plan holds back (decision 0087). It is false only when
/// that is sure: a claim that is not made is a build that waits.
pub(super) async fn anything_here<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    runs: bool,
) -> Result<bool, Failure> {
    let now = state.clock.now();
    let read = S::project_list(state, team, now).await.map_err(unavailable)?;
    let builds = read.waiting.iter().filter(|job| !job.kind.is_run());
    let named: BTreeSet<RevisionId> = builds.map(|job| job.kind.revision().clone()).collect();
    if !named.is_empty() {
        let ours: Vec<ProjectId> = read.projects.iter().map(|project| project.id.clone()).collect();
        if !state.deployments.removed(&ours, &named).await.map_err(unavailable)?.is_empty() {
            return Ok(true);
        }
    }
    let deploys: Vec<BranchApp> = read.waiting.iter().filter_map(deploy_of).collect();
    if !deploys.is_empty() && !state.plan().held_among(team, &deploys).await.map_err(unavailable)?.is_empty()
    {
        return Ok(true);
    }
    let (to, queue) = apps_and_jobs(&read, now);
    Ok(!to.nothing_for(&queue, read.bucket, server, runs))
}
