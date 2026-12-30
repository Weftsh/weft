use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::redeploys::KeptBecause;
use weft_domain::{BuildEnd, ProjectId, ProjectSlug, RepoRef, RevisionStatus, ServerId, TeamId, Timestamp};
use weft_ports::{DeletedBranches, DeploymentStore, JobQueue};
use weft_testkit::block_on;

use super::*;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;

#[derive(Default)]
struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
}

impl World {
    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: BuildPolicy::default(),
            gate: Unbilled,
        }
    }

    /// `branch` deployed and built at `commit` on the one server.
    fn deployed(&self, branch: &str, commit: &str) -> Revision {
        let (revision, _) = block_on(self.builds().deploy(&project(), branch, None)).unwrap();
        let server = ServerId::parse("s1").unwrap();
        let job = block_on(self.builds().claim(&server, &TeamId::first(), &[project()])).unwrap().unwrap();
        let built = Some(commit.to_owned());
        block_on(self.builds().report(&job.id, &server, BuildEnd::Ready, Vec::new(), built, None)).unwrap();
        self.clock.advance(Duration::from_secs(60));
        block_on(self.deployments.revision(&project().id, &revision.id)).unwrap().unwrap()
    }
}

fn project() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

const MAIN: &str = "1111111111111111111111111111111111111111";
const FEATURE: &str = "2222222222222222222222222222222222222222";

#[test]
fn deploys_again_the_commits_production_and_each_preview_run_each_a_new_revision() {
    let world = World::default();
    let live = world.deployed("main", MAIN);
    world.deployed("feature", FEATURE);
    let done =
        block_on(world.builds().redeploy(&project(), &[EnvTarget::Production, EnvTarget::Preview])).unwrap();
    let made: Vec<_> = done
        .made
        .iter()
        .map(|(_, r)| (r.branch.as_str(), r.commit.as_deref(), r.environment, r.status))
        .collect();
    assert_eq!(
        made,
        [
            ("main", Some(MAIN), EnvTarget::Production, RevisionStatus::Building),
            ("feature", Some(FEATURE), EnvTarget::Preview, RevisionStatus::Building),
        ]
    );
    assert!(done.made.iter().all(|(_, revision)| revision.id != live.id), "each one is a new revision");
    assert_eq!(block_on(world.deployments.revisions(&project().id)).unwrap().len(), 4);
}

#[test]
fn a_dry_run_says_what_it_would_deploy_again_and_deploys_nothing() {
    let world = World::default();
    world.deployed("main", MAIN);
    let plan = block_on(world.builds().would_redeploy(&project(), &[EnvTarget::Production])).unwrap();
    assert_eq!(plan.deploy.iter().map(|r| r.commit.as_str()).collect::<Vec<_>>(), [MAIN]);
    assert_eq!(block_on(world.deployments.revisions(&project().id)).unwrap().len(), 1);
}

#[test]
fn deploys_nothing_for_an_environment_the_change_was_not_for_nor_one_never_deployed() {
    let world = World::default();
    world.deployed("main", MAIN);
    let done = block_on(world.builds().redeploy(&project(), &[EnvTarget::Preview])).unwrap();
    assert_eq!(done, Redeployed::default());
}

#[test]
fn leaves_production_on_its_old_values_when_its_branch_has_moved_and_says_so() {
    let world = World::default();
    world.deployed("main", MAIN);
    let moved = Project { production_branch: "release".to_owned(), ..project() };
    let done = block_on(world.builds().redeploy(&moved, &[EnvTarget::Production])).unwrap();
    assert!(done.made.is_empty());
    assert_eq!(
        done.kept.iter().map(|k| &k.because).collect::<Vec<_>>(),
        [&KeptBecause::BranchChanged { now: "release".to_owned() }]
    );
}

/// `DeployAgain` of `specs/tla/PreviewRemoval.tla`; "redeployed" is what goes wrong.
#[test]
fn deploys_no_preview_again_whose_branch_was_deleted_and_says_so() {
    let world = World::default();
    world.deployed("main", MAIN);
    world.deployed("feature", FEATURE);
    let later = Timestamp::from_millis(u64::MAX);
    block_on(world.deployments.branch_deleted(&project().id, "feature", later)).unwrap();
    let both = [EnvTarget::Production, EnvTarget::Preview];
    let plan = block_on(world.builds().would_redeploy(&project(), &both)).unwrap();
    let done = block_on(world.builds().redeploy(&project(), &both)).unwrap();
    assert_eq!(plan.kept, done.kept, "a dry run says the same");
    let said: Vec<_> = done.kept.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "The preview of feature keeps the old values: its branch was deleted on GitHub, which removes it within 7 \
          days. A push of feature keeps it, and a new commit takes the new values"
        ]
    );
    assert_eq!(done.made.iter().map(|(_, r)| r.branch.as_str()).collect::<Vec<_>>(), ["main"]);
    assert_eq!(block_on(world.deployments.revisions(&project().id)).unwrap().len(), 3);
}

/// The branch is deleted once the previews to deploy again were chosen: the store says so as the deployment is written.
#[test]
fn deploys_no_preview_again_whose_branch_is_deleted_meanwhile() {
    let world = World::default();
    let before = world.deployed("feature", FEATURE);
    let deploys = || block_on(world.builds().deploy_preview_again(&project(), "feature", FEATURE));
    assert_eq!(deploys().unwrap().unwrap().commit, before.commit);
    block_on(world.deployments.branch_deleted(&project().id, "feature", Timestamp::from_millis(9))).unwrap();
    assert_eq!(deploys(), Ok(None));
    assert_eq!(block_on(world.jobs.open(&project().id)), Ok(1), "nor is a build queued");
}

/// Each way but a folder's (`uploads_tests.rs`), of a project stopped once more than when what they rest on was made.
#[test]
fn whatever_makes_a_deploy_gives_it_the_stops_of_its_project_now() {
    let world = World::default();
    world.deployed("main", MAIN);
    let preview = world.deployed("feature", FEATURE);
    let builds = world.builds();
    let stopped = |stops| Project { stops, ..project() };
    let stood = block_on(world.deployments.history(&project().id)).unwrap();
    let promoted = block_on(builds.promote_preview(&stopped(1), &preview, (&stood.0, &stood.1))).unwrap();
    assert_eq!((preview.stops, promoted.promoted_from, promoted.stops), (0, Some(preview.id), 1));

    let (deployed, _) = block_on(builds.deploy(&stopped(2), "main", None)).unwrap();
    let said = weft_domain::GitHubIds::new(None, None, None);
    let (pushed, _) =
        block_on(builds.deploy_push(&stopped(3), "main", FEATURE, said, None)).unwrap().unwrap();
    let again = block_on(builds.deploy_preview_again(&stopped(4), "feature", FEATURE)).unwrap().unwrap();
    assert_eq!([deployed.stops, pushed.stops, again.stops], [2, 3, 4]);
    let kept = block_on(world.deployments.revisions(&project().id)).unwrap();
    assert_eq!(kept.iter().map(|r| r.stops).collect::<Vec<_>>(), [4, 3, 2, 1, 0, 0], "as it is kept too");
}

/// A changed variable builds production's own build of a promoted preview again, from a preview made before the stop.
#[test]
fn a_promoted_preview_deployed_again_has_the_stops_of_its_project_now() {
    let world = World::default();
    let preview = world.deployed("feature", FEATURE);
    let stood = block_on(world.deployments.history(&project().id)).unwrap();
    block_on(world.builds().promote_preview(&project(), &preview, (&stood.0, &stood.1))).unwrap();
    let server = ServerId::parse("s1").unwrap();
    let job = block_on(world.builds().claim(&server, &TeamId::first(), &[project()])).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None)).unwrap();
    let stopped = Project { stops: 1, ..project() };
    let done = block_on(world.builds().redeploy(&stopped, &[EnvTarget::Production])).unwrap();
    let made: Vec<_> = done.made.iter().map(|(_, r)| (r.promoted_from.clone(), r.stops)).collect();
    assert_eq!(made, [(Some(preview.id), 1)]);
}
