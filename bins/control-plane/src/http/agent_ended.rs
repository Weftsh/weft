//! What follows a build's end, or a deploy's with nothing built: its folder let go, its pull requests and its team's
//! webhooks told, the move it was for cancelled, and the funnel's last step.

use weft_domain::{EnvTarget, JobId, JobKind, RevisionStatus, ServerId, TeamId};
use weft_ports::JobQueue;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Says of deploys the team has no plan for that they ended, failed, with nothing of them built (decision 0087).
pub(super) async fn held_back<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    refused: &[weft_domain::Revision],
) {
    for revision in refused {
        crate::hooks::deploy_ended(state, revision).await;
        ended(state, team, revision).await;
    }
}

/// What follows a deployment's end: a deploy's folder goes once its build has ended (decision 0096; a prebuild's report
/// ends nothing), and the pull requests of its branch are told.
pub(super) async fn ended<S: Stores>(state: &AppState<S>, team: &TeamId, revision: &weft_domain::Revision) {
    if revision.status != RevisionStatus::Building {
        super::uploads::ended(state, team, &revision.project, &revision.id).await;
    }
    state.tell_pull_requests(&revision.project, &revision.branch);
}

/// A rebuild of `revision` that failed on a server an app it runs as was moving to is that move's stage failing
/// (decision 0071): the move is cancelled and the app stays where it was. Where production was only pointed at it, the
/// activity log says so.
pub(super) async fn rebuild_failed<S: Stores>(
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
    if apps.contains(&EnvTarget::Production) {
        super::standing_in::failed(state, team, server, revision, why).await?;
    }
    Ok(())
}

/// The funnel's last step (decision 0028): production went live, the project's first time or again.
pub(super) async fn live_url_event<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    revision: &weft_domain::Revision,
) {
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
