//! Promoting a preview (decision 0248, `specs/tla/AppKeys.tla`): its commit is built again as production's, which goes
//! live once it is ready unless a person chose something else since; the preview stays the preview it was.

use weft_domain::redeploys::Redeploy;
use weft_domain::{AliasError, BuildEnd, EnvTarget, JobKind, Revision, RevisionId, RevisionStatus, TeamId};
use weft_ports::DeploymentStore;
use weft_testkit::block_on;

use super::{NEXT, PUSHED, World, project, server};
use crate::builds::BuildError;
use crate::deployments::DeployError;

/// s1 builds what waits, the oldest first, which ends as `end`: the revision it built, and what as.
fn builds(world: &World, end: BuildEnd) -> (RevisionId, EnvTarget) {
    let claim = world.builds();
    let job = block_on(claim.claim(&server("s1"), &TeamId::first(), &[project().id])).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server("s1"), end, Vec::new(), None, None)).unwrap();
    let JobKind::Build { revision, environment, .. } = job.kind else { panic!("a build") };
    (revision, environment)
}

fn deployed(world: &World, branch: &str, commit: Option<&str>) -> RevisionId {
    let commit = commit.map(str::to_owned);
    let (made, _) = block_on(world.builds().deploy(&project(), branch, commit)).unwrap();
    assert_eq!(builds(world, BuildEnd::Ready).0, made.id);
    made.id
}

fn promote(world: &World, id: &RevisionId) -> Result<Revision, BuildError> {
    block_on(world.builds().promote(&[project()], &project(), id))
}

fn rollback(world: &World) {
    block_on(world.builds().rollback(&[project()], &project())).unwrap();
}

/// Production on its second deploy, and a ready preview of `feature`.
fn with_a_preview() -> (World, [RevisionId; 3]) {
    let world = World::new();
    let first = deployed(&world, "main", Some(PUSHED));
    let second = deployed(&world, "main", Some(PUSHED));
    let preview = deployed(&world, "feature", Some(NEXT));
    (world, [first, second, preview])
}

#[test]
fn builds_a_previews_commit_as_productions_and_serves_it_once_it_is_ready() {
    let (world, [_, second, preview]) = with_a_preview();
    let build = promote(&world, &preview).unwrap();
    assert_eq!((build.environment, build.status), (EnvTarget::Production, RevisionStatus::Building));
    assert_eq!((build.branch.as_str(), build.commit.as_deref()), ("feature", Some(NEXT)));
    assert_eq!(build.promoted_from, Some(preview.clone()));
    assert_eq!(world.production(), Some(second), "it serves what it served until then");
    assert_eq!(promote(&world, &preview).unwrap().id, build.id, "asked again, the build under way");
    assert_eq!(builds(&world, BuildEnd::Ready), (build.id.clone(), EnvTarget::Production));
    assert_eq!(world.production(), Some(build.id.clone()));
    let again = promote(&world, &preview).unwrap_err();
    assert_eq!(again, DeployError::from(AliasError::AlreadyCurrent(build.id)).into());
}

#[test]
fn a_promoted_preview_goes_live_past_a_rollback_and_the_build_the_rollback_held_does_not() {
    let (world, [first, _, preview]) = with_a_preview();
    let (held, _) = block_on(world.builds().deploy(&project(), "main", Some(NEXT.to_owned()))).unwrap();
    rollback(&world);
    let build = promote(&world, &preview).unwrap();
    assert_eq!(builds(&world, BuildEnd::Ready).0, held.id);
    assert_eq!(world.production(), Some(first), "made before the promote, which passed over it");
    assert_eq!(builds(&world, BuildEnd::Ready).0, build.id);
    assert_eq!(world.production(), Some(build.id));
}

#[test]
fn what_a_person_chose_since_holds_against_the_build_of_a_promoted_preview() {
    let (world, [first, second, preview]) = with_a_preview();
    promote(&world, &preview).unwrap();
    promote(&world, &first).unwrap();
    builds(&world, BuildEnd::Ready);
    assert_eq!(world.production(), Some(first), "promoted since");
    let (world, [first, ..]) = with_a_preview();
    let build = promote(&world, &preview).unwrap();
    rollback(&world);
    builds(&world, BuildEnd::Ready);
    assert_eq!(world.production(), Some(first), "rolled back since");
    promote(&world, &second).unwrap();
    promote(&world, &build.id).unwrap();
    assert_eq!(world.production(), Some(build.id), "ready, it is production's own: served as it is");
}

#[test]
fn a_promoted_preview_whose_build_fails_leaves_production_where_it_was() {
    let (world, [_, second, preview]) = with_a_preview();
    promote(&world, &preview).unwrap();
    builds(&world, BuildEnd::Failed("exit 1".to_owned()));
    assert_eq!(world.production(), Some(second));
}

#[test]
fn refuses_to_promote_a_preview_with_no_commit_and_says_what_to_do() {
    let (world, [_, second, _]) = with_a_preview();
    let folder = deployed(&world, "folder", None);
    let refused = promote(&world, &folder).unwrap_err();
    assert_eq!(refused, DeployError::NoCommit(folder).into());
    assert!(refused.to_string().contains("deploy the same code to the production branch"), "{refused}");
    assert_eq!(world.production(), Some(second));
}

/// A push made since is newer than the build under way, which would never take production from it.
#[test]
fn a_preview_promoted_again_after_a_newer_push_is_built_anew_and_goes_live() {
    for pushed_is_live in [true, false] {
        let (world, [_, _, preview]) = with_a_preview();
        let under_way = promote(&world, &preview).unwrap();
        let (pushed, _) =
            block_on(world.builds().deploy(&project(), "main", Some(PUSHED.to_owned()))).unwrap();
        if pushed_is_live {
            block_on(world.builds().deployments().finish(
                &project().id,
                &pushed.id,
                BuildEnd::Ready,
                Vec::new(),
                None,
                None,
            ))
            .unwrap();
            assert_eq!(world.production(), Some(pushed.id));
        }
        let again = promote(&world, &preview).unwrap();
        assert_ne!(again.id, under_way.id, "older than the push, it would never go live");
        assert_eq!(
            promote(&world, &preview).unwrap().id,
            again.id,
            "the build under way, newer than the push"
        );
        while world.production().as_ref() != Some(&again.id) {
            builds(&world, BuildEnd::Ready);
        }
    }
}

#[test]
fn a_push_that_failed_since_leaves_the_build_under_way_the_one_that_goes_live() {
    let (world, [_, _, preview]) = with_a_preview();
    let under_way = promote(&world, &preview).unwrap();
    let (pushed, _) = block_on(world.builds().deploy(&project(), "main", Some(PUSHED.to_owned()))).unwrap();
    let failed = BuildEnd::Failed("exit 1".to_owned());
    block_on(world.builds().deployments().finish(&project().id, &pushed.id, failed, Vec::new(), None, None))
        .unwrap();
    assert_eq!(promote(&world, &preview).unwrap().id, under_way.id);
}

/// One promoted before decision 0248 is in the history, and is never served again.
#[test]
fn a_rollback_passes_over_a_deployment_made_as_a_preview() {
    let (world, [first, second, preview]) = with_a_preview();
    let mut alias = block_on(world.deployments.alias(&project().id)).unwrap();
    let read = alias.version();
    alias.promote(&preview, RevisionStatus::Ready, read).unwrap();
    block_on(world.deployments.save_alias(&project().id, &alias, read)).unwrap();
    deployed(&world, "main", Some(PUSHED));
    rollback(&world);
    assert_eq!(world.production(), Some(second), "what it served before the preview");
    rollback(&world);
    assert_eq!(world.production(), Some(first));
}

/// What a rotation or a changed variable deploys again: the code that was promoted, never the branch's before it.
#[test]
fn production_that_serves_a_promoted_preview_is_deployed_again_as_that() {
    let (world, [_, _, preview]) = with_a_preview();
    promote(&world, &preview).unwrap();
    builds(&world, BuildEnd::Ready);
    let done = block_on(world.builds().redeploy(&project(), &[EnvTarget::Production])).unwrap();
    let [(redeploy, made)] = done.made.as_slice() else { panic!("{done:?}") };
    let expected = Redeploy {
        environment: EnvTarget::Production,
        branch: "feature".to_owned(),
        commit: NEXT.to_owned(),
        promoted_from: Some(preview.clone()),
    };
    assert_eq!((redeploy, &made.promoted_from), (&expected, &Some(preview)));
    assert_eq!(builds(&world, BuildEnd::Ready), (made.id.clone(), EnvTarget::Production));
    assert_eq!(world.production(), Some(made.id.clone()));
}

/// One promoted before decision 0248: production serves the preview itself, until it is promoted or deployed again.
#[test]
fn a_preview_production_serves_itself_is_built_as_productions_when_it_is_promoted_or_deployed_again() {
    let itself = || {
        let (world, [_, _, preview]) = with_a_preview();
        let mut alias = block_on(world.deployments.alias(&project().id)).unwrap();
        let read = alias.version();
        alias.promote(&preview, RevisionStatus::Ready, read).unwrap();
        block_on(world.deployments.save_alias(&project().id, &alias, read)).unwrap();
        (world, preview)
    };
    let (world, preview) = itself();
    let build = promote(&world, &preview).unwrap();
    assert_eq!(builds(&world, BuildEnd::Ready), (build.id.clone(), EnvTarget::Production));
    assert_eq!(world.production(), Some(build.id));
    let (world, preview) = itself();
    let done = block_on(world.builds().redeploy(&project(), &[EnvTarget::Production])).unwrap();
    assert_eq!(done.made[0].1.promoted_from, Some(preview));
    assert_eq!(builds(&world, BuildEnd::Ready), (done.made[0].1.id.clone(), EnvTarget::Production));
    assert_eq!(world.production(), Some(done.made[0].1.id.clone()));
}
