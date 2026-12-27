//! The previews of branches deleted on GitHub 7 days ago go (decision 0258; `PassReads` and `PassRemoves` of
//! `specs/tla/PreviewRemoval.tla`). Every control plane looks every ten minutes: the store takes each waiting removal and
//! removes its deployments in one transaction, so two at once remove a preview once, and one that stops half way leaves
//! it for the next look.

use std::time::Duration;

use weft_domain::{Activity, ProjectId, Removed};
use weft_ports::{ActivityStore, Clock, DeletedBranches};

use crate::state::{AppState, Stores};

/// How often they are looked for.
pub const LOOK_EVERY: Duration = Duration::from_secs(600);

pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        look(&state).await;
    }
}

/// One look. A removal that fails holds up no other, and still waits.
pub async fn look<S: Stores>(state: &AppState<S>) {
    let due = state.deployments.due_removals(state.clock.now()).await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for previews of deleted branches");
        Vec::new()
    });
    for (project, branch) in due {
        if let Err(error) = goes(state, &project, &branch).await {
            tracing::error!(%project, branch, error, "the preview of a deleted branch is left for the next look");
        }
    }
}

/// Removes the preview of `branch`, unless it is the project's production branch by now or was pushed meanwhile.
async fn goes<S: Stores>(state: &AppState<S>, id: &ProjectId, branch: &str) -> Result<(), String> {
    let project = state.projects().by_id(id).await.map_err(|e| e.to_string())?;
    let Some(project) = project.filter(|project| project.production_branch != branch) else {
        return state.deployments.branch_pushed(id, branch).await.map_err(|e| e.to_string());
    };
    let removed = Removed { at: state.clock.now(), by: "github".to_owned() };
    let gone = state.deployments.remove_due(id, branch, removed.clone()).await.map_err(|e| e.to_string())?;
    if gone.is_empty() {
        return Ok(());
    }
    state.changes.announce(Some(&project.team)).await;
    state.tell_pull_requests(id, branch);
    let entry = Activity {
        team: project.team,
        at: removed.at,
        by: removed.by,
        what: format!("removed the preview of {branch} of {}", project.name),
        why: "its branch was deleted on GitHub 7 days before".to_owned(),
        done: true,
    };
    // ast-grep-ignore: entry-written-apart -- a lost entry is in this log (#1393, "Out").
    if let Err(error) = state.activity.record(entry).await {
        // It is removed, so no later look finds it: its deployments say by whom.
        tracing::error!(project = %id, branch, %error, "the activity does not say that a deleted branch's preview went");
    }
    Ok(())
}
