//! Whose turn it is to go live: a deploy that has ended takes none.

use std::task::Poll;

use super::*;
use crate::builds::BuildError;

/// An agent whose answer was lost reports again, and may again: nothing is left to judge, so it waits for nobody.
#[test]
fn a_report_of_a_deploy_that_has_ended_waits_for_no_turn() {
    let team = Team::new();
    for (id, name) in [("prj_1", "shop"), ("prj_2", "blog")] {
        team.deploys(&team.world.project(id, name), "main");
    }
    let both = [team.taken(), team.taken()];
    let ended = both.each_ref().map(|taken| team.reports(taken, BuildEnd::Ready).status);
    assert_eq!(ended, [RevisionStatus::Ready, RevisionStatus::Failed]);
    let (builds, turn) = (team.builds(), block_on(team.world.store.lock_billing(&team.world.team)).unwrap());
    let mut cx = Context::from_waker(Waker::noop());
    for ((server, job), ended) in both.iter().zip(ended) {
        let server = ServerId::parse(server).unwrap();
        let mut again = Box::pin(builds.report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None));
        let Poll::Ready(said) = again.as_mut().poll(&mut cx) else { panic!("it waits for a turn") };
        assert_eq!(said.unwrap().status, ended, "what became of it");
    }
    block_on(team.world.store.unlock_billing(turn));
}

/// The two reports of one deploy, the first's answer lost, that wait together: the second finds it ended.
#[test]
fn a_deploy_reported_twice_at_once_is_judged_once() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    team.deploys(&blog, "main");
    let (first, (server, job)) = (team.taken(), team.taken());
    team.reports(&first, BuildEnd::Ready);
    let (builds, server) = (team.builds(), ServerId::parse(server).unwrap());
    let turn = block_on(team.world.store.lock_billing(&team.world.team)).unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    let mut twice =
        [(); 2].map(|()| Box::pin(builds.report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None)));
    for report in &mut twice {
        assert!(report.as_mut().poll(&mut cx).is_pending(), "it is still building: it waits for its turn");
    }
    block_on(team.world.store.unlock_billing(turn));
    for report in twice {
        assert_eq!(block_on(report).unwrap().status, RevisionStatus::Failed);
    }
    assert_eq!(team.world.logged(), ["held back a deploy of main of blog"], "said once");
}

/// The gate holds the first deploy it is asked of back, and cannot be asked of another.
struct Falters;

impl PlanGate for Falters {
    type Turn = ();

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        match app.branch.as_str() {
            "main" => Ok(Some(NeedsPlan::FirstAppLive)),
            _ => Err(PlanError::Unavailable("the database went away".to_owned())),
        }
    }

    async fn turn(&self, _: &BranchApp) -> Result<Option<()>, PlanError> {
        Ok(None)
    }

    async fn over(&self, (): ()) {}

    async fn told(&self, _: &BranchApp, _: NeedsPlan) -> Result<(), PlanError> {
        Ok(())
    }
}

/// No later claim says it: the deploy has ended, and its job with it.
#[test]
fn a_claim_that_fails_still_says_what_it_held_back() {
    let team = Team::new();
    let blog = team.world.project("prj_2", "blog");
    let held = team.deploys(&blog, "main");
    team.deploys(&blog, "feature/login");
    let server = ServerId::parse("srv_a").unwrap();
    let claim = team.builds_of(Falters);
    let failed = block_on(claim.claim_for(&server, &team.world.team, true, |_| true)).unwrap_err();
    assert!(matches!(failed.error, BuildError::Deploy(_)), "{failed:?}");
    let refused: Vec<_> = failed.refused.into_iter().map(|revision| (revision.id, revision.status)).collect();
    assert_eq!(refused, [(held, RevisionStatus::Failed)]);
}
