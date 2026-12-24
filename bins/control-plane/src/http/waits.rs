//! Why a deployment waits, in the words its list, its project's row and `weft deployments list` show: no server can take
//! it, or one that could is at work on another job.

use std::collections::BTreeMap;

use weft_domain::{Caller, Project, ProjectId, Revision, RevisionId, RevisionStatus, TeamId};

use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Why each of `revisions`, `team`'s, that nobody has begun to build waits; one that is being built, or that ended, is
/// not in the answer. Nothing is read when none is building.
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
    among(state, team, &projects, caller, building.into_iter()).await
}

fn is_building(revision: &Revision) -> bool {
    revision.status == RevisionStatus::Building
}

/// `of`, given all of `team`'s `projects`. Every revision is answered from one read of the team's servers and one of its
/// jobs. `caller` is told the names of the projects it may see, and no other.
pub(super) async fn among<'r, S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    projects: &[Project],
    caller: &Caller,
    revisions: impl Iterator<Item = &'r Revision>,
) -> Result<BTreeMap<RevisionId, String>, Failure> {
    let building: Vec<&Revision> = revisions.filter(|r| is_building(r)).collect();
    let mut waits = BTreeMap::new();
    if building.is_empty() {
        return Ok(waits);
    }
    let ours: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
    let builds = state.builds();
    let to = builds.where_to(team, &ours).await?;
    let mut deploys = Vec::new();
    for revision in building {
        match to.nowhere_for(revision) {
            Some(why) => {
                waits.insert(revision.id.clone(), why.to_string());
            }
            None => deploys.push(revision),
        }
    }
    if deploys.is_empty() {
        return Ok(waits);
    }
    let behind = builds.behind(&to, &ours, &deploys).await?;
    // Whether the team has a bucket matters only where one would help.
    let would_help = behind.values().any(|behind| behind.could_build.is_some());
    let bucket = would_help && state.storage(team).connection().await?.is_some();
    let name_of = |id: &ProjectId| {
        let seen = |project: &&Project| &project.id == id && caller.sees(project);
        projects.iter().find(seen).map(|project| project.name.to_string())
    };
    waits.extend(behind.into_iter().map(|(revision, behind)| (revision, behind.said(bucket, name_of))));
    Ok(waits)
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod tests;
