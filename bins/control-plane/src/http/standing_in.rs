//! Production pointed at a deployment its server has no build of (decision 0036): what the deployment and the answer to
//! a promote show of it meanwhile, and the line of the activity log when the server could not build it.

use weft_contracts::{DeploymentView, MovingOverView};
use weft_domain::{Activity, EnvTarget, Project, ProjectId, Revision, ServerApps, ServerId, TeamId};
use weft_ports::{ActivityStore, Clock, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Who the activity log says built a deployment again.
const WEFT: &str = "weft";

/// What the answer to a promote of `moved` says of production's server, which has not said yet what it serves: that it
/// has no build of it, where `moved` was made as a preview, the previews are built on another server and this one does
/// not say it serves it. None where the server's own word is on `view` already, or nothing says it lacks the build.
pub(super) async fn promoted<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    moved: &Revision,
    view: &DeploymentView,
) -> Result<Option<MovingOverView>, Failure> {
    if view.moving_over.is_some() || moved.environment != EnvTarget::Preview {
        return Ok(view.moving_over.clone());
    }
    let placed = state.servers.placements_of(std::slice::from_ref(&project.id)).await.map_err(unavailable)?;
    let on = |side| placed.iter().find(|p| p.environment == side).map(|p| &p.server);
    let (Some(home), Some(previews)) = (on(EnvTarget::Production), on(EnvTarget::Preview)) else {
        return Ok(None);
    };
    let words = super::app_states::fresh(state, &project.team).await?;
    let lacks = home != previews && !serves(&words, home, &project.id, moved.id.as_str());
    Ok(lacks.then(|| MovingOverView { server: home.to_string(), serves: None, failed: None }))
}

/// Whether `server` last said it serves `revision` of `project`.
fn serves(words: &[ServerApps], server: &ServerId, project: &ProjectId, revision: &str) -> bool {
    let of_it = words.iter().filter(|word| word.server == *server).flat_map(|word| &word.apps);
    of_it.into_iter().any(|app| app.project == *project && app.revision == revision)
}

/// Writes in `team`'s activity log that `server` could not build `revision`, which production points at, and what it
/// goes on serving: once, as the server's word says from then on that a build failed, however often it tries again.
pub(super) async fn failed<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    revision: &Revision,
    why: &str,
) -> Result<(), Failure> {
    let mut words = super::app_states::fresh(state, team).await?;
    words.retain(|word| word.server == *server);
    let Some(over) = MovingOverView::of(&words, &revision.project, revision.id.as_str()) else {
        return Ok(());
    };
    let (Some(serves), None) = (over.serves, over.failed) else { return Ok(()) };
    let ours = state.projects().list(team).await?;
    let Some(project) = ours.into_iter().find(|project| project.id == revision.project) else {
        return Ok(());
    };
    let entry = Activity {
        team: team.clone(),
        at: state.clock.now(),
        by: WEFT.to_owned(),
        what: format!(
            "{server} could not build {} of {}, which its production points at",
            revision.id, project.name
        ),
        why: format!(
            "{}; it goes on serving {serves}, and tries again",
            weft_domain::StandsInFor::held(why).trim_end_matches('.')
        ),
        done: true,
    };
    // ast-grep-ignore: entry-written-apart (a build failed on its server: the list of deployments says it too)
    state.activity.record(entry).await.map_err(unavailable)
}
