//! Which deploy is noted as the one that starts a stopped app: `NotTurnedAway`, `StartedOnPurpose` and `DeployStarts` in
//! `specs/tla/ProjectStop.tla`.

use std::sync::Mutex;

use super::*;

/// Ids as `SequentialIds` has them, and what was noted as that of each job was asked for, right before it is queued.
struct AsQueued<'a> {
    shop: &'a Shop,
    noted: Mutex<Vec<Option<RevisionId>>>,
}

impl Ids for AsQueued<'_> {
    fn next(&self, prefix: &str) -> String {
        if prefix == "job" {
            self.noted.lock().unwrap().push(self.shop.noted());
        }
        self.shop.world.ids.next(prefix)
    }
}

impl Shop {
    /// Stopped, once `n` times.
    fn stopped(n: usize) -> Self {
        let shop = Self::new();
        (0..n).for_each(|_| shop.stops());
        shop
    }

    fn noted(&self) -> Option<RevisionId> {
        self.now().stopped.and_then(|stop| stop.starts_with)
    }

    /// Somebody asks for a deploy of production's, whose request read the project as `read`.
    fn asked(&self, read: &Project) -> Result<Revision, BuildError> {
        let builds = self.world.builds();
        Ok(block_on(builds.deploy_from(&self.projects, read, "main", None, None))?.0)
    }

    /// A deploy that is added, and neither noted nor queued yet.
    fn added(&self) -> Revision {
        block_on(self.world.builds().deployments().start(&self.now(), "main", None)).unwrap()
    }

    /// What was `added` goes on, as its request read the project.
    fn goes_on(&self, read: &Project, added: Revision) -> Result<(Revision, Job), BuildError> {
        block_on(self.world.builds().queue_to_start(&self.projects, read, added))
    }

    fn queued(&self) -> usize {
        block_on(self.world.jobs.open(&project().id)).unwrap()
    }
}

/// `ProjectStopDeploysMC.must-fail-queued-first.cfg`: a server could be handed the build of a deploy that is not noted, and
/// would refuse it.
#[test]
fn a_deploy_is_noted_before_its_build_is_queued() {
    let shop = Shop::stopped(1);
    let ids = AsQueued { shop: &shop, noted: Mutex::default() };
    let World { jobs, deployments, servers, clock, .. } = &shop.world;
    let builds = Builds { jobs, deployments, servers, ids: &ids, clock, policy: POLICY, gate: Unbilled };
    let (deploy, _) = block_on(builds.deploy_from(&shop.projects, &shop.now(), "main", None, None)).unwrap();
    assert_eq!(*ids.noted.lock().unwrap(), [Some(deploy.id)]);
}

/// `ProjectStopMC.must-fail-late-note.cfg` takes the number there is by then, and so an old deploy starts the app.
#[test]
fn a_deploy_is_noted_for_the_stop_its_request_read_and_for_no_other() {
    let shop = Shop::new();
    let ran = shop.now();
    let early = shop.added();
    shop.stops();
    shop.goes_on(&ran, early).unwrap();
    assert_eq!(shop.noted(), None, "asked for while the app ran, and the stop came before it was queued");

    let first = shop.now();
    let between = shop.added();
    shop.stops();
    let second = shop.now();
    shop.goes_on(&first, between).unwrap();
    assert_eq!(shop.now(), second, "asked for before the app was stopped again");

    let since = shop.asked(&second).unwrap();
    assert_eq!(shop.noted(), Some(since.id));
    let late = shop.added();
    shop.starts();
    shop.goes_on(&second, late).unwrap();
    assert_eq!(shop.now().stopped, None, "it was started before the deploy was noted");
}

#[test]
fn the_newest_of_the_deploys_asked_for_is_the_one_that_starts_the_app() {
    let shop = Shop::stopped(1);
    let first = shop.asked(&shop.now()).unwrap();
    assert_eq!(shop.noted(), Some(first.id));
    let second = shop.asked(&shop.now()).unwrap();
    assert_eq!(shop.noted(), Some(second.id));
}

/// `ProjectStopDeploysMC.must-fail-older-note.cfg`: the newer would be refused, and the older's build may fail.
#[test]
fn a_newer_deploy_stays_noted_where_two_requests_note_the_wrong_way_round() {
    // Whether the older's request read the project before the newer was noted, or after.
    for before in [true, false] {
        let shop = Shop::stopped(1);
        let read = shop.now();
        let older = shop.added();
        let newer = shop.asked(&read).unwrap();
        let read = if before { read } else { shop.now() };
        shop.goes_on(&read, older).unwrap();
        assert_eq!(shop.noted(), Some(newer.id));
        assert_eq!(shop.queued(), 2, "the older is refused as a server asks for it");
    }
}

#[test]
fn a_deploy_noted_meanwhile_gives_way_to_a_newer_one_that_read_none() {
    let shop = Shop::stopped(1);
    let read = shop.now();
    shop.asked(&read).unwrap();
    let newer = shop.asked(&read).unwrap();
    assert_eq!(shop.noted(), Some(newer.id));
}

#[test]
fn a_deploy_that_cannot_be_noted_ends_as_failed_and_is_never_queued() {
    let busy =
        "deployments are unavailable right now: others deployed this app at the same moment: deploy again";
    let lost = "deployments are unavailable right now: the project store is unavailable: the fake projects were told to fail";
    for (gone, why) in [(false, busy), (true, lost)] {
        let shop = Shop::stopped(1);
        let read = shop.now();
        let others: Vec<_> = (0..3).map(|_| shop.added().id).collect();
        shop.projects.others_note(if gone { Vec::new() } else { others.clone() });
        shop.projects.fail(gone);
        let refused = shop.asked(&read).unwrap_err();
        shop.projects.fail(false);
        assert_eq!(refused.to_string(), why);
        let newest = block_on(shop.world.deployments.revisions(&project().id)).unwrap().remove(0);
        assert_eq!((newest.status, newest.failure.as_deref()), (RevisionStatus::Failed, Some(why)));
        assert_eq!(shop.queued(), 0);
        assert_eq!(shop.noted(), (!gone).then(|| others[0].clone()), "another's note is as it was");
    }
}

/// A change to the variables that is under way as the app is stopped: nobody asked for its deploy to start anything.
#[test]
fn a_deploy_that_follows_from_something_else_is_not_noted() {
    let shop = Shop::stopped(1);
    shop.deploys("main");
    assert_eq!(shop.noted(), None);
}
