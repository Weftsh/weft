//! What a push event says of a branch's removal (decision 0258): one that says the branch was deleted writes down that its
//! preview goes 7 days on (`Deletion` of `specs/tla/PreviewRemoval.tla`), any other calls that off (`Push`, `QuietPush`).
//! Both are called with the projects the delivery reaches, once its signature is good.

use weft_application::DeployError;
use weft_domain::{Project, Removed};
use weft_ports::{Clock, DeletedBranches};

use super::failure::Failure;
use crate::state::{AppState, Stores};

/// `branch` was deleted: written down whatever a project's pushes do (auto-deploy off, previews off, taken down). The
/// production branch has no preview to remove.
pub(super) async fn deleted<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    branch: &str,
) -> Result<(), Failure> {
    let due = state.clock.now().plus(Removed::AFTER_ITS_BRANCH);
    for project in projects.iter().filter(|project| project.production_branch != branch) {
        state.deployments.branch_deleted(&project.id, branch, due).await.map_err(DeployError::from)?;
    }
    Ok(())
}

/// `branch` was pushed, so it is there again.
pub(super) async fn pushed<S: Stores>(
    state: &AppState<S>,
    projects: &[Project],
    branch: &str,
) -> Result<(), Failure> {
    for project in projects {
        state.deployments.branch_pushed(&project.id, branch).await.map_err(DeployError::from)?;
    }
    Ok(())
}
