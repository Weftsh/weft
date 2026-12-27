//! Production pointed at a deployment its server has no build of (decision 0222): what the deployment and the answer to
//! a promote show of it meanwhile, and the line of the activity log when the server could not build it.

use weft_contracts::{DeploymentView, MovingOverView, RunsOnView};
use weft_domain::{Activity, EnvTarget, Project, ProjectId, Revision, ServerApps, ServerId, TeamId};
use weft_ports::{ActivityStore, Clock, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Who the activity log says built a deployment again.
const WEFT: &str = "weft";

/// The first of the servers `behind`, and the others: those production `runs_on` while it is spread across several, for
/// the last word of a server it has left counts for minutes. On its home alone there are no others.
pub(super) fn of_production(
    behind: Vec<MovingOverView>,
    runs_on: &[RunsOnView],
) -> (Option<MovingOverView>, Vec<MovingOverView>) {
    let alone = runs_on.is_empty();
    let ours = |over: &MovingOverView| alone || runs_on.iter().any(|on| on.server == over.server);
    let mut behind = behind.into_iter().filter(ours);
    let first = behind.next();
    (first, if alone { Vec::new() } else { behind.collect() })
}

/// Puts on `view`, the answer to pointing production at `moved`, what is known of production's server, which may not
/// serve it yet. Its own word that it serves it, or serves another in its place, says all there is. Where it said
/// neither, nobody has said whether its build is still there (`switching`): the server removes builds to keep room on its
/// disk, and production may have moved to it since.
pub(super) async fn pointed<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    moved: &Revision,
    view: &mut DeploymentView,
) -> Result<(), Failure> {
    if view.moving_over.is_some() {
        return Ok(());
    }
    let placed = state.servers.placements_of(std::slice::from_ref(&project.id)).await.map_err(unavailable)?;
    let home = placed.iter().find(|p| p.environment == EnvTarget::Production).map(|p| &p.server);
    let Some(home) = home else { return Ok(()) };
    // Words that cannot be read are words not said: then nobody has said that it serves it.
    let words = super::app_states::fresh(state, &project.team).await.unwrap_or_default();
    if !serves(&words, home, &project.id, moved.id.as_str()) {
        view.switching = Some(home.to_string());
    }
    Ok(())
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
    let behind = MovingOverView::all(&words, &revision.project, revision.id.as_str());
    let Some(over) = behind.into_iter().next() else { return Ok(()) };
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
    // The move `stage_failed` cancelled before this is not what it tells of. Where this write fails, a report is sent
    // again, and writes it then. A build refused at the claim is not: its job has ended. Its server says with its claims
    // that it lacks the build, which is queued again in the next round, and this is written only if that one fails too.
    // ast-grep-ignore: entry-written-apart -- it tells of no change saved here; a refused build's may go unwritten.
    state.activity.record(entry).await.map_err(unavailable)
}
