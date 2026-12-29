//! A deploy whose project was stopped since it was asked for ends, and never goes live by itself: `NoOtherGoesLive` and
//! `OldEnds` in `specs/tla/ProjectStop.tla`, of which `ProjectStopMC.must-fail-unchecked.cfg` compares nothing.

use weft_adapter_fakes::MemoryProjects;
use weft_domain::{RunCommand, RunEnd};
use weft_ports::ProjectStore;

use super::*;
use crate::ended::BuildNotes;
use crate::runs::Runs;

const ASKED_BEFORE: &str =
    "shop was stopped after this deploy was asked for, so it does not go live: deploy again to have it";
const STARTS_NOTHING: &str = "shop is stopped, and this deploy is not the one that starts it, so it does not go live: \
                              deploy again to have it";

struct Shop {
    projects: MemoryProjects,
    world: World,
}

impl Shop {
    fn new() -> Self {
        let projects = MemoryProjects::default();
        block_on(projects.create(project())).unwrap();
        let world = World { deployments: MemoryDeployments::beside(&projects), ..World::new() };
        Self { projects, world }
    }

    fn now(&self) -> Project {
        block_on(self.projects.by_id(&project().id)).unwrap().unwrap()
    }

    fn stops(&self) {
        self.projects.stop_project(
            &project().team,
            &project().name,
            "ana",
            self.world.clock.now(),
            [].into(),
        );
    }

    fn starts(&self) {
        assert!(block_on(self.projects.start(&project().id)).unwrap());
    }

    fn deploys(&self, branch: &str) -> RevisionId {
        block_on(self.world.builds().deploy(&self.now(), branch, Some(PUSHED.to_owned()))).unwrap().0.id
    }

    fn claims(&self) -> Job {
        block_on(self.world.builds().claim(&server("s1"), &TeamId::first(), &[self.now()])).unwrap().unwrap()
    }

    fn reports(&self, job: &Job) -> Result<Revision, BuildError> {
        block_on(self.world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None, None))
    }

    /// Deployed, built and live, or at its branch's address.
    fn live(&self, branch: &str) -> RevisionId {
        self.deploys(branch);
        self.reports(&self.claims()).unwrap().id
    }

    fn kept(&self, id: &RevisionId) -> Revision {
        block_on(self.world.deployments.revision(&project().id, id)).unwrap().unwrap()
    }

    fn alias(&self) -> weft_domain::ProductionAlias {
        block_on(self.world.deployments.alias(&project().id)).unwrap()
    }

    /// The deployments whose teams are to be told, by a look at the queue once nobody reports any more.
    fn looked(&self) -> Vec<Revision> {
        self.world.wait(60);
        block_on(self.world.builds().expire()).unwrap().0
    }

    /// `id` ended failed for `why`, and production serves what it did, `live`, as it stood.
    fn refused(&self, ended: &Revision, why: &str, live: &weft_domain::ProductionAlias) {
        assert_eq!((ended.status, ended.failure.as_deref()), (RevisionStatus::Failed, Some(why)));
        assert_eq!((&self.kept(&ended.id), &self.alias()), (ended, live));
    }
}

#[test]
fn a_deploy_from_before_a_stop_ends_failed_also_once_the_app_runs_again() {
    for (branch, started) in [("main", false), ("main", true), ("feature", false), ("feature", true)] {
        let shop = Shop::new();
        shop.live(branch);
        let (live, placed) = (shop.alias(), block_on(shop.world.servers.placements()).unwrap());
        let old = shop.deploys(branch);
        let job = shop.claims();
        shop.stops();
        if started {
            shop.starts();
        }
        let ended = shop.reports(&job).unwrap();
        assert_eq!(ended.id, old);
        shop.refused(&ended, ASKED_BEFORE, &live);
        assert_eq!(block_on(shop.world.servers.placements()).unwrap(), placed);

        if !started {
            shop.starts();
        }
        shop.refused(&shop.reports(&job).unwrap(), ASKED_BEFORE, &live);
        assert!(shop.looked().contains(&ended), "its team is told, by the queue if by nobody else");
        shop.refused(&ended, ASKED_BEFORE, &live);
        let next = shop.live(branch);
        assert_eq!(shop.kept(&next).status, RevisionStatus::Ready, "asked for since the stop");
        assert_eq!(shop.alias().current() == Some(&next), branch == "main");
    }
}

#[test]
fn while_an_app_is_stopped_the_newest_deploy_asked_for_since_goes_live_and_no_other() {
    let shop = Shop::new();
    shop.live("main");
    let live = shop.alias();
    shop.stops();
    let older = shop.deploys("main");
    assert!(block_on(shop.projects.starts_with(&project().id, &older, 1, None)).unwrap());
    let has = shop.claims();
    assert_eq!(has.kind.revision(), &older);
    let (waits, newer) = (shop.deploys("main"), shop.deploys("main"));
    assert!(block_on(shop.projects.starts_with(&project().id, &newer, 1, Some(&older))).unwrap());

    let next = shop.claims();
    assert_eq!(next.kind.revision(), &newer, "the one that waited is handed to no server");
    shop.refused(&shop.kept(&waits), STARTS_NOTHING, &live);
    let ended = shop.reports(&has).unwrap();
    assert_eq!(ended.id, older);
    shop.refused(&ended, STARTS_NOTHING, &live);
    shop.reports(&next).unwrap();
    assert_eq!((shop.kept(&newer).status, shop.alias().current()), (RevisionStatus::Ready, Some(&newer)));
}

/// The store fails as production was to move, and the app is stopped before the report comes again, or before a look at
/// the queue finds the build, its server gone.
#[test]
fn a_build_that_was_ready_as_its_app_was_stopped_waits_for_a_person() {
    for reported in [true, false] {
        let shop = Shop::new();
        let [passed, live] = [(); 2].map(|()| shop.live("main"));
        block_on(shop.world.builds().deployments().promote(&project().id, &passed)).unwrap();
        block_on(shop.world.builds().deployments().promote(&project().id, &live)).unwrap();
        // Two that a person passed over, one deployed before this build and one after it.
        let [before, late, after] = [(); 3].map(|()| shop.deploys("main"));
        let [_, job, _] = [(); 3].map(|()| shop.claims());
        let read = shop.alias();
        let over = read.clone().passing_over([after.clone(), before.clone()]);
        block_on(shop.world.deployments.save_alias(&project().id, &over, read.version())).unwrap();
        shop.world.deployments.lose_write(2);
        shop.reports(&job).unwrap_err();
        assert!(shop.kept(&late).going_live(&shop.alias(), true));

        shop.stops();
        let ended = if reported {
            shop.reports(&job).unwrap()
        } else {
            shop.looked().into_iter().find(|ended| ended.id == late).expect("its team is told")
        };
        let waits = |ended: &Revision| {
            assert_eq!((ended.status, &ended.failure), (RevisionStatus::Ready, &None));
            assert_eq!(ended.warnings, [ASKED_BEFORE]);
            assert_eq!(&shop.kept(&late), ended);
            assert_eq!(shop.alias().current(), Some(&live));
            assert!(!ended.going_live(&shop.alias(), true));
            assert_eq!(shop.alias().passed_over(), [after.clone(), late.clone(), before.clone()]);
        };
        waits(&ended);
        shop.starts();
        waits(&shop.reports(&job).unwrap());
        shop.looked();
        waits(&ended);
        block_on(shop.world.builds().deployments().promote(&project().id, &late)).unwrap();
        assert_eq!(shop.alias().current(), Some(&late), "a person may still have it");
    }
}

#[test]
fn a_person_moves_production_of_a_stopped_app_to_what_was_there_before() {
    let shop = Shop::new();
    let [first, second] = [(); 2].map(|()| shop.live("main"));
    shop.stops();
    let builds = shop.world.builds();
    let deployments = builds.deployments();
    block_on(deployments.rollback(&project().id)).unwrap();
    assert_eq!((shop.alias().current(), shop.alias().rolled_back()), (Some(&first), true));
    block_on(deployments.promote(&project().id, &second)).unwrap();
    assert_eq!(shop.alias().current(), Some(&second));
    block_on(deployments.rollback(&project().id)).unwrap();
    // Production's build of a preview a person promotes: the rollback stops holding at once.
    let build = shop.kept(&shop.deploys("main"));
    block_on(deployments.await_build(&build)).unwrap();
    assert_eq!((shop.alias().current(), shop.alias().rolled_back()), (Some(&first), false));
}

#[test]
fn a_rebuild_a_prebuild_and_a_run_are_compared_with_no_stop() {
    let shop = Shop::new();
    let live = shop.live("main");
    let as_it_was = (shop.kept(&live), shop.alias());
    // The one deploy among them is at its server as the app is stopped. One that waits then is handed to none.
    let waits = shop.kept(&shop.deploys("main"));
    let deploy = shop.claims();
    let (now, s1) = ([shop.now()], server("s1"));
    let again =
        block_on(shop.world.builds().rebuild(&now, &now[0], &live, &s1, "f1", false)).unwrap().unwrap();
    let World { jobs, deployments, servers, ids, clock } = &shop.world;
    let runs = Runs { jobs, deployments, servers, ids, clock, policy: POLICY };
    let command = RunCommand::parse("npm run migrate").unwrap();
    let run = block_on(runs.start(&shop.now(), None, command)).unwrap();
    shop.stops();

    let mut handed = [(); 2].map(|()| shop.claims());
    handed.sort_by_key(|job| job.id != again.id);
    let [rebuilt, ran] = &handed;
    assert_eq!((&rebuilt.id, &ran.id), (&again.id, &run.id));
    assert_eq!(shop.reports(rebuilt).unwrap(), as_it_was.0);
    block_on(runs.report(&ran.id, &server("s1"), &RunEnd::Exited(0))).unwrap();
    let mut ahead = deploy;
    let JobKind::Build { ahead: is_ahead, .. } = &mut ahead.kind else { panic!("{ahead:?}") };
    *is_ahead = true;
    ahead.lease.state = JobState::Succeeded;
    let left = block_on(shop.world.builds().apply(&ahead, None, BuildNotes::default(), None)).unwrap();
    assert_eq!(left.revision, waits, "its app's server is still to end it");
    assert_eq!((shop.kept(&live), shop.alias()), as_it_was);
}

#[path = "starting_deploys_tests.rs"]
mod starting;
