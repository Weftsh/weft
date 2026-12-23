//! `BuildServers.tla`'s claims, walked over the code.

use super::*;

const SERVERS: [&str; 3] = ["srv_1", "srv_2", "srv_3"];

/// Two deploys of `shop` while `srv_1` is at work, and every order of so many steps: one of the servers does its next
/// thing, `srv_2` goes quiet, or the first deployment is kept ready whatever its job is at. After each, no two servers build
/// `shop` at once, neither one deploy (`NeverBoth`) nor two of them (`OneDeployAtATime`), whichever labels `srv_1` carries.
/// Left alone after that, both deploys end (`EventuallyEnds`), and no job of theirs waits. That is so too with a
/// deployment before them whose build was never queued.
///
/// A deployment and its job are two records, written one after the other: the last two are the ways they can disagree.
#[test]
fn no_two_servers_ever_build_one_app_and_every_deploy_ends_whatever_the_order() {
    for never_queued in [false, true] {
        walk(EVERY, never_queued);
    }
}

/// The same with an app's server that hands its builds over.
#[test]
fn nor_do_they_for_a_server_that_hands_its_builds_over() {
    for never_queued in [false, true] {
        walk("prod,preview", never_queued);
    }
}

fn walk(labels: &'static str, never_queued: bool) {
    const STEPS: u32 = 5;
    const QUIET: usize = SERVERS.len();
    const KEPT_READY: usize = QUIET + 1;
    let ways = KEPT_READY + 1;
    for order in 0..ways.pow(STEPS) {
        let steps: Vec<usize> = (0..STEPS).map(|step| order / ways.pow(step) % ways).collect();
        let world = World::labelled([labels, "build", "build"]);
        if never_queued {
            block_on(world.builds().deployments().start(&project("shop"), "main", None)).unwrap();
        }
        let deploys = [(); 2].map(|()| world.deploy("shop"));
        for step in &steps {
            match SERVERS.get(*step) {
                Some(id) => world.goes_on(id),
                None if *step == KEPT_READY => {
                    let [first, _] = &deploys;
                    if world.revision(first).status == RevisionStatus::Building {
                        world.is_kept_ready(first);
                    }
                }
                None => {
                    world.goes_quiet("srv_2");
                    drop(block_on(world.builds().expire()).unwrap());
                    world.call_in();
                }
            }
            world.builds_shop_once_at_most(&steps);
        }
        let status = |deploy| world.revision(deploy).status;
        let building = || deploys.iter().any(|deploy| status(deploy) == RevisionStatus::Building);
        let mut rounds = 0..12;
        while (building() || !world.waiting().is_empty()) && rounds.next().is_some() {
            for id in SERVERS {
                world.goes_on(id);
                world.builds_shop_once_at_most(&steps);
            }
        }
        // Only for a server that does not build its own does a deploy fail as its builders went quiet.
        let quiet = steps.iter().filter(|step| **step == QUIET).count();
        let may_fail = labels != EVERY && quiet >= POLICY.max_attempts as usize;
        let ended = |deploy| match status(deploy) {
            RevisionStatus::Ready => true,
            RevisionStatus::Failed => may_fail,
            _ => false,
        };
        assert!(deploys.iter().all(ended), "{labels}: {steps:?}: {:?}", deploys.each_ref().map(status));
        assert_eq!(world.waiting(), [], "{labels}: {steps:?}");
    }
}

impl World {
    /// `id` ends the job it holds, or asks for one.
    fn goes_on(&self, id: &str) {
        match self.held_by(id) {
            Some(job) => drop(self.reports(&job, id, BuildEnd::Ready)),
            None => drop(self.asks(id)),
        }
    }

    fn builds_shop_once_at_most(&self, steps: &[usize]) {
        let shop = project("shop").id;
        let built: Vec<_> = self.held().into_iter().filter(|(job, _)| job.kind.app().0 == &shop).collect();
        assert!(built.len() <= 1, "srv_1 is labelled {}: {steps:?}: {built:?}", self.labels[0]);
    }
}
