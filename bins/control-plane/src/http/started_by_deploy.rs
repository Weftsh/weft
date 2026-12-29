//! What follows a deploy's end beside what its team's webhooks are told: a stopped app that it was to start runs from now
//! on, if it went live (decision 1829, `DeployStarts` in `specs/tla/ProjectStop.tla`).

use weft_domain::{EnvTarget, Project, Revision, RevisionStatus};
use weft_ports::{DeploymentStore, ProjectStore};

use super::agent_report::deploy_over;
use crate::state::{AppState, Stores};

/// All of it for `revision`, which ended, and whether it is done: `false` where a store failed, and it is to be asked
/// again. The start comes first, for people wait for it.
pub(crate) async fn after_deploy<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    revision: &Revision,
) -> bool {
    let done = started(state, project, revision).await;
    deploy_over(state, &project.team, revision).await;
    done
}

/// Starts `project` if it was stopped and `revision` is the deploy that starts it, and tells its team's servers. `project`
/// may have been read before the deploy went live. That it was stopped can be relied on, for the stop came before the
/// deploy was asked for, and not which deploy was noted: the write itself compares that.
async fn started<S: Stores>(state: &AppState<S>, project: &Project, revision: &Revision) -> bool {
    let of_production =
        revision.status == RevisionStatus::Ready && revision.environment == EnvTarget::Production;
    if project.stopped.is_none() || !of_production {
        return true;
    }
    match start(state, revision).await {
        Ok(true) => state.changes.announce(Some(&project.team)).await,
        Ok(false) => {}
        Err(error) => {
            tracing::error!(project = %project.id, deployment = %revision.id, %error, "a stopped app was not started by its deploy yet: it is tried again");
            return false;
        }
    }
    true
}

/// Whether `revision` started its project now. One that production does not point at starts nothing: somebody rolled
/// production back before it was ready (decision 0040).
async fn start<S: Stores>(state: &AppState<S>, revision: &Revision) -> Result<bool, String> {
    let alias = state.deployments.alias(&revision.project).await.map_err(|error| error.to_string())?;
    if alias.current() != Some(&revision.id) {
        return Ok(false);
    }
    state.projects.started_by(&revision.project, &revision.id).await.map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "started_by_deploy_tests.rs"]
mod tests;
