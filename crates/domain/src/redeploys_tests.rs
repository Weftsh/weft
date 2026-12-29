use super::*;
use crate::ids::ProjectId;

const DAY: u64 = 24 * 60 * 60 * 1000;
const NOW: u64 = 100 * DAY;

fn revision(id: &str, branch: &str, environment: EnvTarget, commit: Option<&str>, day: u64) -> Revision {
    Revision {
        id: RevisionId::parse(id).unwrap(),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment,
        commit: commit.map(str::to_owned),
        commit_message: None,
        status: RevisionStatus::Ready,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        promoted_from: None,
        stops: 0,
        removed: None,
        created_at: Timestamp::from_millis(day * DAY),
    }
}

fn production(id: &str, commit: &str, day: u64) -> Revision {
    revision(id, "main", EnvTarget::Production, Some(commit), day)
}

fn preview(id: &str, branch: &str, commit: &str, day: u64) -> Revision {
    revision(id, branch, EnvTarget::Preview, Some(commit), day)
}

fn serving(id: &RevisionId) -> Production<'_> {
    Production { serves: Some(id), rolled_back: false, branch: "main" }
}

fn redeploy(environment: EnvTarget, branch: &str, commit: &str) -> Redeploy {
    Redeploy { environment, branch: branch.to_owned(), commit: commit.to_owned(), promoted_from: None }
}

const BOTH: &[EnvTarget] = &[EnvTarget::Production, EnvTarget::Preview];

fn at_now(revisions: &[Revision], production: Production<'_>, targets: &[EnvTarget]) -> Redeploys {
    redeploys(revisions, production, targets, Timestamp::from_millis(NOW))
}

#[test]
fn deploys_again_the_commit_production_serves() {
    let revisions = [production("rev_1", "c1", 98), preview("rev_2", "feature", "f1", 99)];
    let found = at_now(&revisions, serving(&revisions[0].id), &[EnvTarget::Production]);
    assert_eq!(
        found,
        Redeploys { deploy: vec![redeploy(EnvTarget::Production, "main", "c1")], kept: vec![] }
    );
}

#[test]
fn deploys_the_newest_commit_of_productions_branch_so_a_push_still_building_is_never_undone() {
    let mut building = production("rev_2", "c2", 99);
    building.status = RevisionStatus::Building;
    let revisions = [production("rev_1", "c1", 98), building];
    let found = at_now(&revisions, serving(&revisions[0].id), &[EnvTarget::Production]);
    assert_eq!(found.deploy, [redeploy(EnvTarget::Production, "main", "c2")]);
}

#[test]
fn deploys_what_production_serves_while_it_is_rolled_back() {
    let revisions = [production("rev_1", "c1", 97), production("rev_2", "c2", 98)];
    let rolled_back = Production { serves: Some(&revisions[0].id), rolled_back: true, branch: "main" };
    let found = at_now(&revisions, rolled_back, &[EnvTarget::Production]);
    assert_eq!(found.deploy, [redeploy(EnvTarget::Production, "main", "c1")]);
}

#[test]
fn deploys_a_failed_build_again_since_the_change_may_be_what_it_lacked() {
    let mut failed = production("rev_2", "c2", 99);
    failed.status = RevisionStatus::Failed;
    let revisions = [production("rev_1", "c1", 98), failed];
    let found = at_now(&revisions, serving(&revisions[0].id), &[EnvTarget::Production]);
    assert_eq!(found.deploy, [redeploy(EnvTarget::Production, "main", "c2")]);
}

#[test]
fn leaves_out_a_push_the_projects_own_rules_skipped() {
    let mut skipped = production("rev_2", "c2", 99);
    skipped.status = RevisionStatus::Skipped;
    let revisions = [production("rev_1", "c1", 98), skipped];
    let found = at_now(&revisions, serving(&revisions[0].id), &[EnvTarget::Production]);
    assert_eq!(found.deploy, [redeploy(EnvTarget::Production, "main", "c1")]);
}

#[test]
fn deploys_each_recent_preview_at_its_newest_commit_and_production_first() {
    let revisions = [
        production("rev_1", "c1", 90),
        preview("rev_2", "feature", "f1", 95),
        preview("rev_3", "feature", "f2", 96),
        preview("rev_4", "docs", "d1", 99),
    ];
    let found = at_now(&revisions, serving(&revisions[0].id), BOTH);
    assert_eq!(
        found.deploy,
        [
            redeploy(EnvTarget::Production, "main", "c1"),
            redeploy(EnvTarget::Preview, "docs", "d1"),
            redeploy(EnvTarget::Preview, "feature", "f2"),
        ]
    );
}

#[test]
fn leaves_a_preview_nobody_deployed_for_two_weeks_to_its_next_deploy() {
    let revisions = [preview("rev_1", "old", "o1", 100 - 15), preview("rev_2", "fresh", "n1", 100 - 13)];
    let found = at_now(&revisions, Production { serves: None, rolled_back: false, branch: "main" }, BOTH);
    assert_eq!(found, Redeploys { deploy: vec![redeploy(EnvTarget::Preview, "fresh", "n1")], kept: vec![] });
}

#[test]
fn touches_only_the_environments_the_change_was_for() {
    let revisions = [production("rev_1", "c1", 98), preview("rev_2", "feature", "f1", 99)];
    let previews = at_now(&revisions, serving(&revisions[0].id), &[EnvTarget::Preview]);
    assert_eq!(previews.deploy, [redeploy(EnvTarget::Preview, "feature", "f1")]);
    assert_eq!(at_now(&revisions, serving(&revisions[0].id), &[]), Redeploys::default());
}

#[test]
fn deploys_nothing_where_nothing_was_deployed() {
    let none = Production { serves: None, rolled_back: false, branch: "main" };
    assert_eq!(at_now(&[], none, BOTH), Redeploys::default());
}

#[test]
fn says_a_deploy_without_a_commit_cannot_be_made_again_from_here() {
    let folder = revision("rev_2", "main", EnvTarget::Production, None, 99);
    let revisions = [production("rev_1", "c1", 98), folder];
    let found = at_now(&revisions, serving(&revisions[1].id), &[EnvTarget::Production]);
    assert!(found.deploy.is_empty());
    let kept = Kept {
        environment: EnvTarget::Production,
        branch: "main".to_owned(),
        because: KeptBecause::NoCommit,
    };
    assert_eq!(found.kept, std::slice::from_ref(&kept));
    assert!(kept.to_string().starts_with("Production was deployed without a commit"), "{kept}");
}

#[test]
fn says_production_waits_for_its_new_branch_and_leaves_that_branchs_preview_to_it() {
    let revisions = [production("rev_1", "c1", 98), preview("rev_2", "release", "r1", 99)];
    let moved = Production { serves: Some(&revisions[0].id), rolled_back: false, branch: "release" };
    let found = at_now(&revisions, moved, BOTH);
    assert!(found.deploy.is_empty(), "{found:?}");
    assert_eq!(
        found.kept.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["Production serves main, and its branch is release now: deploy release to take the new values"]
    );
}

fn removed(revision: Revision) -> Revision {
    let removed = crate::revision::Removed { at: Timestamp::from_millis(NOW), by: "ada".to_owned() };
    Revision { removed: Some(removed), ..revision }
}

#[test]
fn leaves_out_a_branch_whose_preview_was_removed_and_does_not_name_it() {
    let folder = revision("rev_4", "folder", EnvTarget::Preview, None, 99);
    let revisions = [
        removed(preview("rev_1", "feature", "f1", 97)),
        removed(preview("rev_2", "feature", "f2", 98)),
        removed(folder),
        removed(preview("rev_5", "back", "b1", 98)),
        preview("rev_6", "back", "b1", 99),
    ];
    let none = Production { serves: None, rolled_back: false, branch: "main" };
    let found = at_now(&revisions, none, BOTH);
    assert_eq!(found, Redeploys { deploy: vec![redeploy(EnvTarget::Preview, "back", "b1")], kept: vec![] });
}

#[test]
fn never_deploys_an_older_preview_in_place_of_a_removed_one() {
    let revisions = [preview("rev_1", "feature", "f1", 97), removed(preview("rev_2", "feature", "f2", 98))];
    let none = Production { serves: None, rolled_back: false, branch: "main" };
    assert_eq!(at_now(&revisions, none, BOTH), Redeploys::default());
}

/// A branch that used to be the production branch has deployments made as production's, which go with its preview.
#[test]
fn takes_a_removed_deployment_for_productions_only_while_production_serves_it() {
    let old = Revision { branch: "old".to_owned(), ..production("rev_2", "o1", 98) };
    let revisions = [production("rev_1", "c1", 97), removed(old)];
    let found = at_now(&revisions, serving(&revisions[0].id), BOTH);
    assert_eq!(
        found,
        Redeploys { deploy: vec![redeploy(EnvTarget::Production, "main", "c1")], kept: vec![] }
    );
    let found = at_now(&revisions, serving(&revisions[1].id), BOTH);
    assert_eq!((found.deploy.len(), found.kept.len()), (0, 1), "it runs the old values: {found:?}");
}
