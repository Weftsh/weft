//! What a push deploys (decision 0032), and what GitHub said of it that the deploy keeps (decision 0142).

use weft_ports::DeletedBranches;

use super::*;

#[path = "builds_unbuilt_tests.rs"]
mod unbuilt;

#[test]
fn deploys_a_pushed_commit_once_however_often_it_is_delivered() {
    let world = World::new();
    let first =
        block_on(world.builds().deploy_push(&project(), "feature/x", PUSHED, GitHubIds::default(), None))
            .unwrap();
    let (revision, job) = first.expect("the first delivery deploys");
    assert_eq!(revision.commit.as_deref(), Some(PUSHED));
    let JobKind::Build { commit, .. } = &job.kind else { panic!("a build") };
    assert_eq!(commit.as_deref(), Some(PUSHED));
    assert!(
        block_on(world.builds().deploy_push(&project(), "feature/x", PUSHED, GitHubIds::default(), None))
            .unwrap()
            .is_none()
    );
    // The same commit on another branch, or the next commit, is a deploy of its own.
    assert!(
        block_on(world.builds().deploy_push(&project(), "main", PUSHED, GitHubIds::default(), None))
            .unwrap()
            .is_some()
    );
    assert!(
        block_on(world.builds().deploy_push(&project(), "feature/x", NEXT, GitHubIds::default(), None))
            .unwrap()
            .is_some()
    );
}

/// `PushAdds` of `specs/tla/PreviewRemoval.tla`: a deletion written down while the push asked GitHub for its pull request.
#[test]
fn a_pushed_deployment_calls_off_the_removal_of_its_branch() {
    let world = World::new();
    let said = GitHubIds::default;
    let push = |commit| block_on(world.builds().deploy_push(&project(), "feature/x", commit, said(), None));
    push(PUSHED).unwrap().expect("a deploy");
    let shop = project().id;
    block_on(world.deployments.branch_deleted(&shop, "feature/x", Timestamp::from_millis(9))).unwrap();
    push(NEXT).unwrap().expect("a deploy");
    assert!(block_on(world.deployments.waiting_removals(&shop)).unwrap().is_empty());
}

#[test]
fn deploys_a_pushed_commit_again_after_it_failed() {
    let world = World::new();
    let (_, job) =
        block_on(world.builds().deploy_push(&project(), "main", PUSHED, GitHubIds::default(), None))
            .unwrap()
            .unwrap();
    let claimed = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
    assert_eq!(claimed.id, job.id);
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Failed("flaky".into()),
        Vec::new(),
        None,
        None,
    ))
    .unwrap();
    assert!(
        block_on(world.builds().deploy_push(&project(), "main", PUSHED, GitHubIds::default(), None))
            .unwrap()
            .is_some()
    );
}

/// A push of `commit` to `branch`, as GitHub said it, and the revision it made.
fn push(world: &World, branch: &str, commit: &str, said: GitHubIds) -> Revision {
    block_on(world.builds().deploy_push(&project(), branch, commit, said, None)).unwrap().unwrap().0
}

#[test]
fn a_push_keeps_what_github_said_of_it_and_a_deploy_of_its_commit_keeps_it_too() {
    let world = World::new();
    let said = GitHubIds::new(Some(117_716_146), Some("ada"), Some(7));
    let pushed = push(&world, "feature/x", PUSHED, said.clone());
    let read = block_on(world.deployments.revision(&project().id, &pushed.id)).unwrap().unwrap();
    assert_eq!(read.github.as_ref(), Some(&said));
    // A change to a variable deploys the same commit again (decision 0109), and so does someone asking for it.
    let (again, _) =
        block_on(world.builds().deploy(&project(), "feature/x", Some(PUSHED.to_owned()))).unwrap();
    assert_eq!(again.github.as_ref(), Some(&said), "the same commit, so the same author and pull request");
}

#[test]
fn a_deploy_of_anything_a_push_did_not_say_keeps_only_the_repositorys_id() {
    let world = World::new();
    push(&world, "feature/x", PUSHED, GitHubIds::new(Some(117_716_146), Some("ada"), Some(7)));
    let repo_only = Some(GitHubIds::new(Some(117_716_146), None, None));
    let (head, _) = block_on(world.builds().deploy(&project(), "feature/x", None)).unwrap();
    assert_eq!(head.github, repo_only, "the branch's head may be any commit: its author is not known");
    let (other, _) = block_on(world.builds().deploy(&project(), "main", Some(PUSHED.to_owned()))).unwrap();
    assert_eq!(other.github, repo_only, "the same commit on another branch has its own pull request");
}

#[test]
fn a_project_no_push_reached_says_nothing_of_github() {
    let world = World::new();
    let (asked, _) = block_on(world.builds().deploy(&project(), "main", Some(PUSHED.to_owned()))).unwrap();
    assert_eq!(asked.github, None);
    let said = push(&world, "main", NEXT, GitHubIds::default());
    assert_eq!(said.github, Some(GitHubIds::default()), "a push that said nothing is still GitHub's");
}

#[test]
fn a_push_keeps_the_commits_message_and_a_redeploy_of_that_commit_keeps_it_too() {
    let world = World::new();
    let message = "Fix the cart\n\nIt dropped the last item.";
    let (pushed, _) =
        block_on(world.builds().deploy_push(&project(), "main", PUSHED, GitHubIds::default(), Some(message)))
            .unwrap()
            .unwrap();
    assert_eq!(pushed.commit_message.as_deref(), Some("Fix the cart\n\nIt dropped the last item."));
    let (again, _) = block_on(world.builds().deploy(&project(), "main", Some(PUSHED.to_owned()))).unwrap();
    assert_eq!(
        again.commit_message.as_deref(),
        Some("Fix the cart\n\nIt dropped the last item."),
        "a redeploy of the same commit keeps the message the push kept"
    );
}

#[test]
fn a_build_report_fills_in_a_message_the_push_did_not_say() {
    let world = World::new();
    let (_, job) =
        block_on(world.builds().deploy_push(&project(), "main", PUSHED, GitHubIds::default(), None))
            .unwrap()
            .unwrap();
    let claimed = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
    assert_eq!(claimed.id, job.id);
    let finished = block_on(world.builds().report(
        &job.id,
        &server("s1"),
        BuildEnd::Ready,
        Vec::new(),
        Some(PUSHED.to_owned()),
        Some("Bump deps\n\nLockfile only.".into()),
    ))
    .unwrap();
    assert_eq!(finished.commit_message.as_deref(), Some("Bump deps\n\nLockfile only."));
}
