//! Promoting a preview (decision 0248, `specs/tla/AppKeys.tla`): its commit is built again as production's, which goes
//! live once it is ready unless a person chose something else since; the preview stays the preview it was.

use weft_domain::redeploys::Redeploy;
use weft_domain::{
    AliasError, BuildEnd, EnvTarget, JobKind, ProductionAlias, Project, Removed, Revision, RevisionId,
    RevisionStatus, TeamId, Timestamp,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};
use weft_testkit::block_on;

use super::{NEXT, PUSHED, World, project, server};
use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::promoting::{Moved, ReadToMove};

/// A promote and a rollback as the API makes them, with all they go by read right before.
impl<Q: JobQueue, D: DeploymentStore, S: ServerStore + MoveStore + SpreadStore, I: Ids, C: Clock, G: PlanGate>
    Builds<'_, Q, D, S, I, C, G>
{
    pub(crate) async fn promote(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &RevisionId,
    ) -> Result<Revision, BuildError> {
        let (alias, made) = self.deployments.history(&project.id).await.unwrap();
        let read = ReadToMove { ours, project, placed: self.placed(project).await, stood: (&alias, &made) };
        let found = self.deployments().promotable(&project.id, revision, read.stood).await?;
        if found.environment == EnvTarget::Preview {
            return self.promote_preview(project, &found, read.stood).await;
        }
        Ok(self.promote_from(read, &found).await?.revision)
    }

    pub(crate) async fn rollback(&self, ours: &[Project], project: &Project) -> Result<Revision, BuildError> {
        let (alias, made) = self.deployments.history(&project.id).await.unwrap();
        let read = ReadToMove { ours, project, placed: self.placed(project).await, stood: (&alias, &made) };
        Ok(self.rollback_from(read).await?.revision)
    }

    async fn placed(&self, project: &Project) -> bool {
        let placed = self.servers.placements_of(std::slice::from_ref(&project.id)).await.unwrap();
        placed.iter().any(|p| p.environment == EnvTarget::Production)
    }
}

/// s1 builds what waits, the oldest first, which ends as `end`: the revision it built, and what as.
fn builds(world: &World, end: BuildEnd) -> (RevisionId, EnvTarget) {
    let claim = world.builds();
    let job = block_on(claim.claim(&server("s1"), &TeamId::first(), &[project()])).unwrap().unwrap();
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

/// From before a stop, the build under way never goes live (decision 1829).
#[test]
fn a_preview_promoted_again_after_its_project_was_stopped_is_built_anew_and_goes_live() {
    let (world, [_, _, preview]) = with_a_preview();
    let under_way = promote(&world, &preview).unwrap();
    let started = Project { stops: 1, ..project() };
    let promote = || {
        let ours = [started.clone()];
        block_on(world.builds().promote(&ours, &started, &preview)).unwrap().id
    };
    let again = promote();
    assert_ne!(again, under_way.id);
    assert_eq!(promote(), again, "the build under way, asked for since the stop");
    let claim = world.builds();
    let ours = std::slice::from_ref(&started);
    let job = block_on(claim.claim(&server("s1"), &TeamId::first(), ours)).unwrap().unwrap();
    assert_eq!((job.kind.revision(), world.status(&under_way.id)), (&again, RevisionStatus::Failed));
    block_on(claim.report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None, None)).unwrap();
    assert_eq!(world.production(), Some(again));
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

/// Production on the last of `main`'s three deploys, after one of `release` that was made as production's and never served.
fn on_its_third() -> (World, [RevisionId; 4]) {
    let world = World::new();
    let before = Project { production_branch: "release".to_owned(), ..project() };
    let release = block_on(world.builds().deployments().start(&before, "release", None)).unwrap().id;
    let (shop, ready) = (project().id, RevisionStatus::Ready);
    block_on(world.deployments.set_status(&shop, &release, ready, None, Vec::new(), None, None)).unwrap();
    let [first, second, third] = [(); 3].map(|()| deployed(&world, "main", Some(PUSHED)));
    (world, [release, first, second, third])
}

/// Production moved to `to`, or rolled back, by what was `read` of it.
fn moves(
    world: &World,
    to: Option<&RevisionId>,
    (alias, made): &(ProductionAlias, Vec<Revision>),
) -> Result<Moved, BuildError> {
    let (ours, builds) = ([project()], world.builds());
    let read = ReadToMove { ours: &ours, project: &ours[0], placed: true, stood: (alias, made) };
    let Some(to) = to else { return block_on(builds.rollback_from(read)) };
    let found = block_on(builds.deployments().promotable(&ours[0].id, to, read.stood))?;
    block_on(builds.promote_from(read, &found))
}

/// The write is refused where the alias moved on since the read (`AliasSwap.tla`, `PreviewRemoval.tla`): with another
/// promote, a rollback or a removal once between the two, it all is read again, and ends as if it was asked for after.
#[test]
fn a_move_of_production_ends_as_if_asked_after_what_happened_between_its_read_and_its_write() {
    type Meanwhile = fn(&World, &[RevisionId; 4]);
    fn removes(world: &World, branch: &str) {
        let removed = Removed { at: Timestamp::from_millis(9), by: "ana".to_owned() };
        block_on(world.deployments.remove_branch(&project().id, branch, None, removed)).unwrap();
    }
    let meanwhile: [Meanwhile; 5] = [
        |world, [_, first, ..]| drop(promote(world, first).unwrap()),
        |world, [_, _, second, _]| drop(promote(world, second).unwrap()),
        |world, _| rollback(world),
        |world, _| removes(world, "release"),
        |world, _| removes(world, "main"),
    ];
    let read = |world: &World| block_on(world.deployments.history(&project().id)).unwrap();
    let mut refused = Vec::new();
    for happens in meanwhile {
        for to in [Some(0), Some(1), None] {
            let ((world, made), (asked_after, _)) = (on_its_third(), on_its_third());
            let to = to.map(|n: usize| &made[n]);
            let before = read(&world);
            happens(&world, &made);
            happens(&asked_after, &made);
            let ended = moves(&world, to, &before);
            let expected = moves(&asked_after, to, &read(&asked_after));
            assert_eq!(read(&world), read(&asked_after));
            match ended {
                Ok(moved) => {
                    assert!(moved.in_between, "{moved:?}");
                    assert_eq!(moved.alias, read(&world).0, "the alias as it was written");
                    assert_eq!(Moved { in_between: false, ..moved }, expected.unwrap());
                }
                Err(why) => {
                    assert_eq!(why, expected.unwrap_err());
                    refused.push(why);
                }
            }
        }
    }
    let [release, first, ..] = on_its_third().1;
    let expected = [DeployError::from(AliasError::AlreadyCurrent(first)), DeployError::Gone(release)];
    assert_eq!(refused, expected.map(BuildError::from));
}

#[test]
fn a_move_of_production_nobody_came_between_goes_by_what_was_read_alone() {
    let (world, [_, first, second, _]) = on_its_third();
    let before = block_on(world.deployments.history(&project().id)).unwrap();
    let reads = world.deployments.times_read();
    let moved = moves(&world, Some(&first), &before).unwrap();
    assert_eq!((moved.revision.id, moved.in_between), (first, false));
    let before = (moved.alias, before.1);
    let back = moves(&world, None, &before).unwrap();
    assert_eq!(
        (back.revision.id != second, back.in_between),
        (true, false),
        "to the third, which it served last"
    );
    assert_eq!(world.deployments.times_read(), reads);
}
