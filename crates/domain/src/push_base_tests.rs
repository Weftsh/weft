//! The table that holds `push_base` to `specs/tla/PushPaths.tla`. A row names the step of the model it is for, or the
//! broken version (in backticks) that would get it wrong. A failure says the row's line.

use super::*;
use crate::revision::Removed;
use crate::time::Timestamp;
use crate::{ProjectId, ProjectSlug, RepoRef, TeamId};
use EnvTarget::Production;
use RevisionStatus::{Building, Failed, Ready, Skipped};

const X: &str = "feature/x";

fn shop() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: Default::default(),
        freeze: Default::default(),
        memory: Default::default(),
        firewall: Default::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        build: Default::default(),
        imported_from: None,
        stopped: None,
        stops: 0,
        created_at: Timestamp::from_millis(0),
    }
}

fn id(n: u8) -> RevisionId {
    RevisionId::parse(&format!("rev_{n}")).unwrap()
}

/// Deployment `n` of `branch`, at commit `c<n>`.
fn made(n: u8, branch: &str, status: RevisionStatus) -> Revision {
    Revision {
        id: id(n),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: EnvTarget::for_branch(branch, "main"),
        promoted_from: None,
        stops: 0,
        commit: Some(format!("c{n}")),
        commit_message: None,
        status,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: Timestamp::from_millis(0),
        removed: None,
    }
}

fn of_folder(n: u8, branch: &str) -> Revision {
    Revision { commit: None, ..made(n, branch, Ready) }
}

fn removed(n: u8, branch: &str, status: RevisionStatus) -> Revision {
    let by = Removed { at: Timestamp::from_millis(1), by: "ana".to_owned() };
    Revision { removed: Some(by), ..made(n, branch, status) }
}

/// Production's build of a preview of [`X`] that somebody promoted.
fn promoted(n: u8, status: RevisionStatus) -> Revision {
    Revision { environment: Production, promoted_from: Some(id(1)), ..made(n, X, status) }
}

/// One made while its branch had the other environment.
fn made_as(environment: EnvTarget, revision: Revision) -> Revision {
    Revision { environment, ..revision }
}

fn nothing() -> ProductionAlias {
    ProductionAlias::default()
}

fn serving(n: u8) -> ProductionAlias {
    ProductionAlias::from_parts(Some(id(n)), Vec::new(), 10, 1, false)
}

fn rolled_back_to(n: u8) -> ProductionAlias {
    ProductionAlias::from_parts(Some(id(n)), Vec::new(), 10, 1, true)
}

const BUILDS: Compare<'_> =
    Compare::Deploy("a deployment that may change what the branch serves is still being built");
const MOVES: Compare<'_> = Compare::Deploy("production is still to move to a deployment that is ready");
const EMPTY: Compare<'_> = Compare::Deploy("production serves nothing yet");
const UNKNOWN: Compare<'_> = Compare::Deploy("what production serves is not among its deployments");
const FOLDER: Compare<'_> = Compare::Deploy("what the branch serves came from a folder and has no commit");
const PRODUCTIONS: Compare<'_> = Compare::Deploy("what the branch serves was made as production's");

/// One row: a push of `branch`, the deployments newest first, what production serves, and what is expected: what to
/// compare with, the newest and the one served, 0 for none.
#[track_caller]
fn row(
    branch: &str,
    revisions: &[Revision],
    alias: &ProductionAlias,
    (compare, newest, serves): (Compare<'_>, u8, u8),
) {
    let [newest, serves] = [newest, serves].map(|n| (n > 0).then(|| id(n)));
    let expected = PushBase { compare, newest: newest.as_ref(), serves: serves.as_ref() };
    assert_eq!(push_base(&shop(), branch, alias, revisions), expected);
}

#[test]
fn a_push_to_the_production_branch_is_compared_with_what_production_serves() {
    let main = |n, status| made(n, "main", status);
    let old = |status| made_as(Production, made(2, "master", status));
    let c1 = Compare::Commit("c1");
    // `ready-only`: one is building.
    row("main", &[main(2, Building), main(1, Ready)], &serving(1), (BUILDS, 2, 1));
    // `not-yet-live`: one is ready, and production is still to move to it.
    row("main", &[main(2, Ready), main(1, Ready)], &serving(1), (MOVES, 2, 1));
    // `promoted-not-counted`: under way, about to go live, and as the newest.
    row("main", &[promoted(2, Building), main(1, Ready)], &serving(1), (BUILDS, 2, 1));
    row("main", &[promoted(2, Ready), main(1, Ready)], &serving(1), (MOVES, 2, 1));
    row("main", &[promoted(2, Failed), main(1, Ready)], &serving(1), (c1, 2, 1));
    // `Serves`: a promoted preview's build.
    row("main", &[promoted(2, Ready), main(1, Ready)], &serving(2), (Compare::Commit("c2"), 2, 2));
    // `newest-ready`: a person promoted an older one, or rolled back to it.
    row("main", &[main(2, Ready), main(1, Ready)], &serving(1).passing_over([id(2)]), (c1, 2, 1));
    row("main", &[main(2, Ready), main(1, Ready)], &rolled_back_to(1), (c1, 2, 1));
    // `Reads`, since = 0: production serves nothing, or a folder's, and an older commit is not taken in its place.
    row("main", &[], &nothing(), (EMPTY, 0, 0));
    row("main", &[main(1, Failed)], &nothing(), (EMPTY, 1, 0));
    row("main", &[of_folder(2, "main"), main(1, Ready)], &serving(2), (FOLDER, 2, 2));
    // `last-push`: failed and skipped ones are passed over.
    row("main", &[main(3, Skipped), main(2, Failed), main(1, Ready)], &serving(1), (c1, 3, 1));
    // The model has one branch: another's count for nothing.
    row("main", &[made(3, X, Building), made(2, X, Ready), main(1, Ready)], &serving(1), (c1, 1, 1));
    // Not in the model: what a branch that was the production branch before still brings live, and a hole in the list.
    row("main", &[old(Building), main(1, Ready)], &serving(1), (BUILDS, 1, 1));
    row("main", &[old(Ready), main(1, Ready)], &serving(1), (MOVES, 1, 1));
    row("main", &[main(2, Failed)], &serving(1), (UNKNOWN, 2, 1));
}

#[test]
fn a_push_to_a_previews_branch_is_compared_with_what_its_address_serves() {
    let x = |n, status| made(n, X, status);
    let c2 = Compare::Commit("c2");
    let left = Compare::ProductionBranch;
    // `Serves`: its newest ready one.
    row(X, &[x(3, Ready), x(2, Ready)], &nothing(), (Compare::Commit("c3"), 3, 3));
    // `ready-only`: one is building.
    row(X, &[x(3, Building), x(2, Ready)], &nothing(), (BUILDS, 3, 2));
    // `CommitOf`: it serves nothing, so it is as where it left the production branch.
    row(X, &[made(1, "main", Ready)], &serving(1), (left, 0, 0));
    row(X, &[x(2, Failed), made(1, "main", Ready)], &serving(1), (left, 2, 0));
    // `Reads`, since = 0: a folder's, and an older commit is not taken in its place.
    row(X, &[of_folder(3, X), x(2, Ready)], &nothing(), (FOLDER, 3, 3));
    // `last-push`: failed and skipped ones are passed over.
    row(X, &[x(4, Skipped), x(3, Failed), x(2, Ready)], &nothing(), (c2, 4, 2));
    // `Live`: a removed one is not there, however its build ends.
    row(X, &[removed(3, X, Ready), x(2, Ready)], &nothing(), (c2, 2, 2));
    row(X, &[removed(3, X, Building), x(2, Ready)], &nothing(), (c2, 2, 2));
    // `newest-only`: a failed one stays the newest as the served one before it is removed.
    row(X, &[x(3, Failed), removed(2, X, Ready)], &nothing(), (left, 3, 0));
    // Production's builds of its promoted previews are not its own, and another branch's count for nothing.
    row(X, &[promoted(3, Ready), x(2, Ready)], &serving(3), (c2, 2, 2));
    row(X, &[promoted(3, Building), x(2, Ready)], &nothing(), (c2, 2, 2));
    row(X, &[made(4, "main", Building), made(3, "y", Building), x(2, Ready)], &nothing(), (c2, 2, 2));
    // `Serves`: one made as production's has the address too, so an older one is not taken in its place.
    row(X, &[made_as(Production, x(3, Ready)), x(2, Ready)], &serving(3), (PRODUCTIONS, 3, 3));
}
