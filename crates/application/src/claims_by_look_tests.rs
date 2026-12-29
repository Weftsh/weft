//! `Builds::claim_by_look` against what happens between the look and the claim, and against `Builds::claim_for`, which
//! reads for itself. What was read only chooses the job: a job goes to one server (`specs/tla/JobLease.tla`), an app's
//! to the server it is on by then (`Placement.tla`), and none is of what was removed (`PreviewRemovalQueue.tla`).

use weft_domain::{MoveEvent, Removed, RevisionStatus};

use super::*;
use crate::LookedAt;

#[path = "builds_stopped_tests.rs"]
mod stopped;

impl World {
    fn looks(&self) -> LookedAt {
        let projects = Self::ours().to_vec();
        let to = block_on(self.builds().where_to(&TeamId::first(), &projects)).unwrap();
        LookedAt { projects, to, queue: block_on(self.queue()) }
    }

    fn claims(&self, id: &str, runs: bool, looked: &LookedAt) -> Claim {
        let builds = self.builds();
        block_on(builds.claim_by_look(&server(id), &TeamId::first(), self.bucket, runs, looked)).unwrap()
    }

    /// The job `id` is handed by what was `looked` at.
    fn is_handed(&self, id: &str, looked: &LookedAt) -> Option<JobId> {
        self.claims(id, true, looked).job.map(|job| job.id)
    }

    /// Ada removes the previews of `name`.
    fn removes(&self, name: &str) {
        let removed = Removed { at: self.clock.now(), by: "ada".to_owned() };
        block_on(self.deployments.remove_branch(&project(name).id, "topic", None, removed)).unwrap();
    }

    fn status(&self, job: &Job) -> RevisionStatus {
        let found = block_on(self.deployments.revision(job.kind.app().0, job.kind.revision()));
        found.unwrap().unwrap().status
    }

    /// `srv_1` runs the previews of `shop` and builds for nobody; `srv_2` and `srv_3` only build.
    fn with_builders() -> Self {
        let world = World { bucket: true, ..World::new() };
        world.says("srv_1", "prod,preview", X86);
        for id in ["srv_2", "srv_3"] {
            world.says(id, "build", X86);
        }
        world.puts(("shop", EnvTarget::Preview), "srv_1");
        world
    }

    /// A ready preview of `shop` whose build `srv_1` lacks, which waits to be built there again.
    fn preview_built_again(&self) -> Job {
        self.puts(("shop", EnvTarget::Preview), "srv_1");
        let commit = Some("a".repeat(40));
        block_on(self.builds().deploy(&project("shop"), "topic", commit)).unwrap();
        let first = self.asks("srv_1").unwrap();
        self.reports(&first, "srv_1", BuildEnd::Ready);
        let (builds, shop, srv_1) = (self.builds(), project("shop"), server("srv_1"));
        let ours = Self::ours();
        let again = builds.rebuild(&ours, &shop, first.kind.revision(), &srv_1, "folder_1", false);
        block_on(again).unwrap().unwrap()
    }
}

/// Of a new app too, which both servers read as placed nowhere.
#[test]
fn a_deploy_another_server_took_since_the_look_is_handed_to_that_one_only() {
    let world = World::default();
    for id in ["srv_1", "srv_2"] {
        world.says(id, EVERY, X86);
    }
    let deploy = world.deploys("new", PRODUCTION);
    let looked = world.looks();
    assert_eq!(world.is_handed("srv_1", &looked), Some(deploy.id));
    assert_eq!(world.is_handed("srv_2", &looked), None);
    assert_eq!(world.is_handed("srv_1", &looked), None, "nor to its own server twice");
}

#[test]
fn a_prebuild_another_server_took_since_the_look_is_handed_to_that_one_only() {
    let world = World::with_builders();
    let ahead = world.ahead_of(&world.deploys("shop", EnvTarget::Preview));
    let looked = world.looks();
    assert_eq!(world.is_handed("srv_2", &looked), Some(ahead.id));
    assert_eq!(world.is_handed("srv_3", &looked), None);
}

#[test]
fn a_deploy_whose_app_was_placed_elsewhere_since_the_look_is_for_the_server_it_is_on() {
    let world = World::new();
    world.says("srv_2", EVERY, X86);
    let deploy = world.deploys("shop", PRODUCTION);
    let looked = world.looks();
    assert!(world.moves(("shop", PRODUCTION), "srv_1", "srv_2"));
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        let id = MoveId::parse("mov_shop").unwrap();
        assert!(block_on(world.servers.advance(&id, event, world.clock.now(), None)).unwrap());
    }
    assert_eq!(world.is_handed("srv_1", &looked), None);
    assert_eq!(world.is_handed("srv_2", &world.looks()), Some(deploy.id));
}

#[test]
fn a_deploy_removed_since_the_look_is_not_built() {
    let world = World::new();
    world.puts(("shop", EnvTarget::Preview), "srv_1");
    let deploy = world.deploys("shop", EnvTarget::Preview);
    let looked = world.looks();
    world.removes("shop");
    let claim = world.claims("srv_1", true, &looked);
    assert_eq!((claim.job, claim.ended.0.len()), (None, 1));
    assert_eq!(world.status(&deploy), RevisionStatus::Skipped);
}

/// Nothing looks at its deployment once it is taken, so what was removed is read after the look.
#[test]
fn a_prebuild_of_a_preview_removed_since_the_look_is_not_built() {
    let world = World::with_builders();
    let deploy = world.deploys("shop", EnvTarget::Preview);
    world.ahead_of(&deploy);
    let looked = world.looks();
    world.removes("shop");
    assert_eq!(world.is_handed("srv_2", &looked), None);
    assert_eq!(world.status(&deploy), RevisionStatus::Skipped);
}

/// `srv_2` would build it ahead for `srv_1`, which is at work: the prebuild is queued by the claim that takes it.
#[test]
fn a_preview_removed_since_the_look_is_not_built_ahead_for_a_server_at_work() {
    for is_removed in [false, true] {
        let world = World::at_work(true, EVERY);
        world.puts(("shop", EnvTarget::Preview), "srv_1");
        world.deploys("shop", EnvTarget::Preview);
        let looked = world.looks();
        if is_removed {
            world.removes("shop");
        }
        assert_eq!(world.is_handed("srv_2", &looked).is_none(), is_removed);
    }
}

#[test]
fn a_preview_removed_since_the_look_is_built_again_only_while_production_can_go_back_to_it() {
    for is_kept in [false, true] {
        let world = World::new();
        let again = world.preview_built_again();
        if is_kept {
            let (shop, revision) = (project("shop").id, again.kind.revision());
            let mut alias = block_on(world.deployments.alias(&shop)).unwrap();
            let read = alias.version();
            alias.promote(revision, RevisionStatus::Ready, read).unwrap();
            block_on(world.deployments.save_alias(&shop, &alias, read)).unwrap();
        }
        let looked = world.looks();
        world.removes("shop");
        assert_eq!(world.is_handed("srv_1", &looked), is_kept.then_some(again.id));
    }
}

/// With nothing between the two, a claim by the look does what one that reads for itself does, whatever there is.
#[test]
fn whatever_the_world_a_claim_by_its_look_is_the_claim_that_reads_for_itself() {
    let handed = Cell::new(0_u32);
    let config = Config { cases: 1000, failure_persistence: None, ..Config::default() };
    let run = TestRunner::new(config).run(&(worlds(), prop::bool::weighted(0.8)), |(world, runs)| {
        // A claim changes the world, so each is made in one of its own.
        for id in IDS.iter().take(world.1.len()) {
            let (reads, by_look) = (made(&world), made(&world));
            let (team, ours) = (TeamId::first(), World::ours());
            let claim = reads.builds();
            let claim = block_on(claim.claim_for(&server(id), &team, reads.bucket, &ours, runs)).unwrap();
            prop_assert_eq!(&by_look.claims(id, runs, &by_look.looks()), &claim);
            prop_assert_eq!(by_look.rows(), reads.rows());
            handed.set(handed.get() + u32::from(claim.job.is_some()));
        }
        Ok(())
    });
    run.unwrap();
    assert!(handed.get() >= 300, "only {} claims were handed a job", handed.get());
}
