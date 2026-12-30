//! What a push is compared with before it may be skipped because none of its project's deploy paths changed (decision
//! 2516): the first step of `specs/tla/PushPaths.tla`, `Reads`. Whatever cannot be told deploys.

use crate::alias::{ProductionAlias, RevisionStatus};
use crate::env::EnvTarget;
use crate::ids::RevisionId;
use crate::project::Project;
use crate::revision::Revision;

/// What to do with a push, as far as the project's deployments say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare<'a> {
    /// Deploy it without comparing, with why, for a log.
    Deploy(&'static str),
    /// Compare it with this commit, which its branch serves.
    Commit(&'a str),
    /// Compare it with where its branch left the production branch: it serves nothing of its own.
    ProductionBranch,
}

/// What a push read. The step that writes a skip looks whether `newest` and `serves` are still the same (`Skips`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushBase<'a> {
    pub compare: Compare<'a>,
    /// The branch's newest deployment that was not removed, whatever its status. On the production branch, production's
    /// build of a promoted preview counts, though it bears the preview's branch.
    pub newest: Option<&'a RevisionId>,
    /// The deployment the branch serves: production's own, or a preview's newest ready one that was not removed.
    pub serves: Option<&'a RevisionId>,
}

/// What a push of `branch` is compared with. `alias` and `revisions`, newest first, are the project's as of one moment
/// (`history` of the store): the alias says what production serves, and what it is still to move to.
pub fn push_base<'a>(
    project: &Project,
    branch: &str,
    alias: &'a ProductionAlias,
    revisions: &'a [Revision],
) -> PushBase<'a> {
    let production = project.environment_for(branch) == EnvTarget::Production;
    let of_branch = |r: &Revision| match r.promoted_from {
        Some(_) => production,
        None => r.branch == branch,
    };
    let newest = revisions.iter().find(|r| r.removed.is_none() && of_branch(r)).map(|r| &r.id);
    let (serves, served) = if production {
        let current = alias.current();
        (current, revisions.iter().find(|r| Some(&r.id) == current))
    } else {
        let served = revisions.iter().find(|r| r.branch == branch && r.answers_for_its_branch());
        (served.map(|r| &r.id), served)
    };
    // One made as production's goes live also when its branch is the production branch no more (decision 0065).
    let building = |r: &Revision| {
        r.status == RevisionStatus::Building
            && r.removed.is_none()
            && (of_branch(r) || production && r.environment == EnvTarget::Production)
    };
    let compare = if revisions.iter().any(building) {
        Compare::Deploy("a deployment that may change what the branch serves is still being built")
    } else if production && is_moving(alias, revisions) {
        Compare::Deploy("production is still to move to a deployment that is ready")
    } else {
        match (serves, served) {
            (None, _) if production => Compare::Deploy("production serves nothing yet"),
            (None, _) => Compare::ProductionBranch,
            (Some(_), None) => Compare::Deploy("what production serves is not among its deployments"),
            (Some(_), Some(r)) if !production && r.environment == EnvTarget::Production => {
                Compare::Deploy("what the branch serves was made as production's")
            }
            (Some(_), Some(r)) => r.commit.as_deref().map_or(
                Compare::Deploy("what the branch serves came from a folder and has no commit"),
                Compare::Commit,
            ),
        }
    };
    PushBase { compare, newest, serves }
}

/// Whether production is still to move to one of `revisions` by itself (`Going`).
fn is_moving(alias: &ProductionAlias, revisions: &[Revision]) -> bool {
    let mut newer = true;
    revisions.iter().any(|r| {
        newer &= !alias.ends_newer(&r.id);
        r.going_live(alias, newer)
    })
}

#[cfg(test)]
#[path = "push_base_tests.rs"]
mod tests;
