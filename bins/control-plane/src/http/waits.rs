//! Why a deployment waits, in the words its list, its project's row and `weft deployments list` show: no server can take
//! it, the one its app runs on has too little memory for it, or one that could is at work on another job.

use std::collections::BTreeMap;

use weft_application::{App, Queue, WhereTo};
use weft_domain::memory_moves::NewServerMemory;
use weft_domain::placement::Behind;
use weft_domain::{Caller, Project, ProjectId, Revision, RevisionId, RevisionStatus};

/// Why each of `revisions` that nobody has begun to build waits, by where the deploys of their team, whose `projects`
/// these are, go and its `queue`, and by what a deploy of each app that is short of `memory` says, and what a server has
/// that Weft would add; one that is being built, or that ended, is not in the answer. `caller` is told the names of the
/// projects it may see, and no other.
pub(super) fn among(
    (to, queue): (&WhereTo, &Queue),
    memory: (&BTreeMap<App, String>, Option<NewServerMemory>),
    bucket: bool,
    projects: &[Project],
    caller: &Caller,
    revisions: Vec<&Revision>,
) -> BTreeMap<RevisionId, String> {
    let (mut waits, deploys) = refused((to, queue), memory, revisions.into_iter().filter(|r| is_building(r)));
    waits.extend(said(to.behind(queue, &deploys), bucket, projects, caller));
    waits
}

/// Whether one of `revisions` waits for memory with an app that no server has yet.
pub(super) fn any_new_app_for_memory(to: &WhereTo, revisions: &[&Revision]) -> bool {
    let mut building = revisions.iter().filter(|r| is_building(r));
    building.any(|revision| to.nowhere_for(revision).is_some_and(|why| why.for_want_of_memory()))
}

fn is_building(revision: &Revision) -> bool {
    revision.status == RevisionStatus::Building
}

/// Why each of `building` that no server can take waits, or that its app's own has no memory for, and the others.
fn refused<'r>(
    (to, queue): (&WhereTo, &Queue),
    (memory, new): (&BTreeMap<App, String>, Option<NewServerMemory>),
    building: impl IntoIterator<Item = &'r Revision>,
) -> (BTreeMap<RevisionId, String>, Vec<&'r Revision>) {
    let (mut waits, mut deploys) = (BTreeMap::new(), Vec::new());
    for revision in building {
        let nowhere = to.nowhere_said(revision, new);
        let no_room = || {
            let why = to.no_room_for(queue, revision)?;
            let said = queue.app_waited_for(revision).and_then(|app| memory.get(&app));
            Some(said.cloned().unwrap_or_else(|| why.to_string()))
        };
        match nowhere.or_else(no_room) {
            Some(why) => {
                waits.insert(revision.id.clone(), why);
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
