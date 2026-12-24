//! Why a deployment waits, in the words its list, its project's row and `weft deployments list` show: no server can take
//! it, or one that could is at work on another job.

use std::collections::BTreeMap;

use weft_application::{Queue, WhereTo};
use weft_domain::placement::Behind;
use weft_domain::{Caller, Project, ProjectId, Revision, RevisionId, RevisionStatus, TeamId};

use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Why each of `revisions`, `team`'s, that nobody has begun to build waits; one that is being built, or that ended, is
/// not in the answer. Nothing is read when none is building. Every revision is answered from one read of the team's
/// servers and one of its jobs. `caller` is told the names of the projects it may see, and no other.
pub(super) async fn of<'r, S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    caller: &Caller,
    revisions: impl Iterator<Item = &'r Revision>,
) -> Result<BTreeMap<RevisionId, String>, Failure> {
    let building: Vec<&Revision> = revisions.filter(|r| is_building(r)).collect();
    if building.is_empty() {
        return Ok(BTreeMap::new());
    }
    let projects = state.projects().list(team).await?;
    let ours: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
    let builds = state.builds();
    let to = builds.where_to(team, &ours).await?;
    let (mut waits, deploys) = nowhere(&to, building);
    let behind = builds.behind(&to, &ours, &deploys).await?;
    // Whether the team has a bucket matters only where one would help.
    let would_help = behind.values().any(|behind| behind.could_build.is_some());
    let bucket = would_help && state.storage(team).connection().await?.is_some();
    waits.extend(said(behind, bucket, &projects, caller));
    Ok(waits)
}

/// `of`, by where the deploys of the team of `projects` go and its `queue`, both read already.
pub(super) fn among<'r>(
    to: &WhereTo,
    queue: &Queue,
    bucket: bool,
    projects: &[Project],
    caller: &Caller,
    revisions: impl Iterator<Item = &'r Revision>,
) -> BTreeMap<RevisionId, String> {
    let (mut waits, deploys) = nowhere(to, revisions.filter(|r| is_building(r)));
    waits.extend(said(to.behind(queue, &deploys), bucket, projects, caller));
    waits
}

fn is_building(revision: &Revision) -> bool {
    revision.status == RevisionStatus::Building
}

/// Why each of `building` that no server can take waits, and the others.
fn nowhere<'r>(
    to: &WhereTo,
    building: impl IntoIterator<Item = &'r Revision>,
) -> (BTreeMap<RevisionId, String>, Vec<&'r Revision>) {
    let (mut waits, mut deploys) = (BTreeMap::new(), Vec::new());
    for revision in building {
        match to.nowhere_for(revision) {
            Some(why) => {
                waits.insert(revision.id.clone(), why.to_string());
            }
            None => deploys.push(revision),
        }
    }
    (waits, deploys)
}

/// What each waits `behind`, in words for `caller`.
fn said(
    behind: BTreeMap<RevisionId, Behind>,
    bucket: bool,
    projects: &[Project],
    caller: &Caller,
) -> impl Iterator<Item = (RevisionId, String)> {
    let name_of = |id: &ProjectId| {
        let seen = |project: &&Project| &project.id == id && caller.sees(project);
        projects.iter().find(seen).map(|project| project.name.to_string())
    };
    behind.into_iter().map(move |(revision, behind)| (revision, behind.said(bucket, name_of)))
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod tests;
