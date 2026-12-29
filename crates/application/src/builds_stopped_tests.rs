//! A deploy that waits to be built as its project is stopped (decision 1829), held to `OldNotHandedOut`, `OldEnds` and
//! `NotTurnedAway` of `specs/tla/ProjectStop.tla`: each test has a server ask both ways a claim is answered.

use std::collections::BTreeSet;

use weft_domain::Stop;

use super::*;

const ASKED_BEFORE: &str =
    "shop was stopped after this deploy was asked for, so it does not go live: deploy again to have it";
const STARTS_NOTHING: &str = "shop is stopped, and this deploy is not the one that starts it, so it does not go live: \
                              deploy again to have it";

/// Whether the claim chooses by what its look read, or reads for itself.
const BOTH: [bool; 2] = [true, false];

/// `name` as it runs after `stops` stops.
fn after(stops: u64, name: &str) -> Project {
    Project { stops, ..project(name) }
}

/// Shop as it is stopped, with `deploy` noted as the one to start it.
fn stopped(number: u64, deploy: Option<&Job>) -> Project {
    let starts_with = deploy.map(|job| job.kind.revision().clone());
    let (by, at) = ("octocat".to_owned(), Timestamp::from_millis(5));
    Project {
        stopped: Some(Stop { number, by, at, starts_with, waits: BTreeSet::new() }),
        ..after(number, "shop")
    }
}

impl World {
    /// A deploy asked for as its project stood as `project`, of `main` or `topic`.
    fn asked(&self, project: &Project, environment: EnvTarget) -> Job {
        self.clock.advance(Duration::from_millis(1));
        let branch = if environment == PRODUCTION { "main" } else { "topic" };
        block_on(self.builds().deploy(project, branch, None)).unwrap().1
    }

    /// The claim of `id`, by a list of the team's projects that has `stands`.
    fn claims_with(&self, id: &str, stands: &Project, by_look: bool) -> Claim {
        let mut projects = Self::ours().to_vec();
        *projects.iter_mut().find(|project| project.id == stands.id).unwrap() = stands.clone();
        if by_look {
            return self.claims(id, true, &LookedAt { projects, ..self.looks() });
        }
        let builds = self.builds();
        block_on(builds.claim_for(&server(id), &TeamId::first(), self.bucket, &projects, true)).unwrap()
    }
}

fn handed(claim: &Claim) -> Option<&JobId> {
    claim.job.as_ref().map(|job| &job.id)
}

/// The deployments a claim ended, each with how and why.
fn ended(claim: &Claim) -> Vec<(&RevisionId, RevisionStatus, Option<&str>)> {
    claim.ended.0.iter().map(|r| (&r.id, r.status, r.failure.as_deref())).collect()
}

fn failed<'a>(job: &'a Job, why: &'a str) -> (&'a RevisionId, RevisionStatus, Option<&'a str>) {
    (job.kind.revision(), RevisionStatus::Failed, Some(why))
}

#[test]
fn a_deploy_from_before_the_last_stop_ends_and_its_server_gets_the_next_job() {
    for by_look in BOTH {
        for (stops, stands) in [(0, stopped(1, None)), (1, after(2, "shop")), (0, after(2, "shop"))] {
            let world = World::new();
            let old = world.asked(&after(stops, "shop"), PRODUCTION);
            let next = world.deploys("blog", PRODUCTION);
            let claim = world.claims_with("srv_1", &stands, by_look);
            assert_eq!(handed(&claim), Some(&next.id));
            assert_eq!(ended(&claim), [failed(&old, ASKED_BEFORE)]);
            world.reports(&next, "srv_1", BuildEnd::Ready);
            assert_eq!(world.claims_with("srv_1", &stands, by_look), Claim::default(), "said once");
        }
    }
}

#[test]
fn a_deploy_asked_for_since_the_last_stop_is_handed_out_past_an_old_one_of_its_app() {
    for by_look in BOTH {
        let world = World::new();
        let old = world.asked(&project("shop"), PRODUCTION);
        let since = world.asked(&after(1, "shop"), PRODUCTION);
        let claim = world.claims_with("srv_1", &after(1, "shop"), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&since.id), vec![failed(&old, ASKED_BEFORE)]));
    }
}

/// Ids are no order: here the older one's comes after the newer one's.
#[test]
fn of_two_asked_for_since_the_stop_the_one_older_than_the_deploy_that_starts_it_ends() {
    for by_look in BOTH {
        let world = World::new();
        while !world.ids.next("rev").ends_with("_7") {}
        let asked = [(); 2].map(|()| world.asked(&stopped(1, None), PRODUCTION));
        let [older, newer] = &asked;
        assert!(older.kind.revision() > newer.kind.revision(), "{asked:?}");
        let claim = world.claims_with("srv_1", &stopped(1, Some(newer)), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&newer.id), vec![failed(older, STARTS_NOTHING)]));
    }
}

/// `NotTurnedAway`: the claim read the project, and then somebody stopped it or asked for a deploy, which was noted and
/// queued before the claim read the queue.
#[test]
fn a_deploy_noted_since_the_projects_were_read_is_handed_out() {
    for by_look in BOTH {
        let world = World::new();
        let noted = world.asked(&stopped(1, None), PRODUCTION);
        let claim = world.claims_with("srv_1", &stopped(1, None), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&noted.id), vec![]), "nothing was noted yet");

        let world = World::new();
        let before = world.asked(&stopped(1, None), PRODUCTION);
        let noted = world.asked(&stopped(1, Some(&before)), PRODUCTION);
        let read = stopped(1, Some(&before));
        assert_eq!(handed(&world.claims_with("srv_1", &read, by_look)), Some(&before.id));
        world.reports(&before, "srv_1", BuildEnd::Failed("exit 1".to_owned()));
        let claim = world.claims_with("srv_1", &read, by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&noted.id), vec![]), "an older one was noted");

        let world = World::new();
        let noted = world.asked(&stopped(2, None), PRODUCTION);
        let late = world.asked(&stopped(1, None), PRODUCTION);
        let claim = world.claims_with("srv_1", &stopped(1, Some(&late)), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&noted.id), vec![]), "it was stopped again since");
    }
}

#[test]
fn an_old_deploy_takes_no_place_and_no_prebuild_and_the_one_it_has_is_not_built() {
    for by_look in BOTH {
        let world = World { bucket: true, ..World::default() };
        world.says("srv_1", "prod", X86);
        world.says("srv_2", "build", X86);
        let old = world.asked(&project("new"), PRODUCTION);
        let claim = world.claims_with("srv_1", &after(1, "new"), by_look);
        assert_eq!((handed(&claim), claim.queued_ahead, claim.ended.0.len()), (None, false, 1));
        assert_eq!(world.status(&old), RevisionStatus::Failed);
        assert_eq!(block_on(world.servers.placements()).unwrap(), []);
        assert!(block_on(world.builds().prebuilds_of(&[&old])).unwrap().is_empty());

        world.puts(("shop", PRODUCTION), "srv_1");
        let old = world.asked(&project("shop"), PRODUCTION);
        let ahead = world.ahead_of(&old);
        let claim = world.claims_with("srv_2", &after(1, "shop"), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (None, vec![failed(&old, ASKED_BEFORE)]));
        let left = block_on(world.jobs.get(&ahead.id)).unwrap().unwrap().lease.state;
        assert!(matches!(left, JobState::Failed { .. }), "{left:?}");
    }
}

#[test]
fn a_build_whose_lease_ran_out_is_not_handed_out_again_once_its_project_was_stopped() {
    for by_look in BOTH {
        let world = World::new();
        let old = world.asked(&project("shop"), PRODUCTION);
        assert_eq!(handed(&world.claims_with("srv_1", &project("shop"), by_look)), Some(&old.id));
        world.clock.advance(POLICY.lease);
        let claim = world.claims_with("srv_1", &stopped(1, None), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (None, vec![failed(&old, ASKED_BEFORE)]));
    }
}

#[test]
fn a_rebuild_and_a_command_from_before_a_stop_are_handed_out_once_the_project_is_started() {
    for by_look in BOTH {
        let world = World::new();
        let again = world.preview_built_again();
        let claim = world.claims_with("srv_1", &after(1, "shop"), by_look);
        assert_eq!((handed(&claim), ended(&claim)), (Some(&again.id), vec![]));
        world.reports(&again, "srv_1", BuildEnd::Ready);
        let run = world.queues("job_run", ("shop", PRODUCTION), "srv_1", true);
        assert_eq!(handed(&world.claims_with("srv_1", &after(1, "shop"), by_look)), Some(&run.id));
    }
}

#[test]
fn an_old_deploy_that_was_removed_is_skipped_and_nobody_is_told_that_it_failed() {
    for by_look in BOTH {
        let world = World::new();
        world.puts(("shop", EnvTarget::Preview), "srv_1");
        let old = world.asked(&project("shop"), EnvTarget::Preview);
        world.removes("shop");
        assert_eq!(handed(&world.claims_with("srv_1", &after(1, "shop"), by_look)), None);
        assert_eq!(world.status(&old), RevisionStatus::Skipped);
    }
}

#[test]
fn only_a_project_that_waits_for_the_deploy_that_starts_it_has_all_that_it_ever_deployed_read() {
    let world = World::new();
    let deploy = world.asked(&project("shop"), PRODUCTION);
    let run = world.queues("job_run", ("shop", PRODUCTION), "srv_1", true);
    let reads = |stands: Project, waiting: &[&Job]| {
        let before = world.deployments.times_read();
        let waiting: Vec<Job> = waiting.iter().map(|job| (*job).clone()).collect();
        block_on(world.builds().passed_by_stop(&[stands, project("blog")], &waiting)).unwrap();
        world.deployments.times_read() - before
    };
    assert_eq!(reads(project("shop"), &[&deploy, &run]), 0);
    assert_eq!(reads(after(1, "shop"), &[&run]), 0);
    assert_eq!(reads(after(1, "shop"), &[&deploy, &run]), 0, "it runs again");
    assert_eq!(reads(stopped(1, None), &[&deploy, &run]), 0, "nothing is to start it");
    assert_eq!(reads(stopped(1, Some(&deploy)), &[&run]), 0);
    assert_eq!(reads(stopped(1, Some(&deploy)), &[&deploy, &run]), 1);
}

#[test]
fn a_claim_that_cannot_read_what_waits_of_a_project_that_was_stopped_fails_and_ends_nothing() {
    let world = World::new();
    let old = world.asked(&project("shop"), PRODUCTION);
    world.deployments.fail_reads(true);
    let passed = block_on(world.builds().passed_by_stop(&[after(1, "shop")], std::slice::from_ref(&old)));
    assert!(passed.is_err(), "{passed:?}");
    world.deployments.fail_reads(false);
    assert_eq!(world.status(&old), RevisionStatus::Building);
}
