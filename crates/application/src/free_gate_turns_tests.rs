//! Whose turn it is to go live: a deploy that has ended takes none, and one told that too many wait is reported again, or
//! built again, and never lost.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;

use weft_domain::{BranchApp, JobState, NeedsPlan};
use weft_ports::{BillingStoreError, JobQueue, MOST_WAIT_FOR_BILLING, UNTOLD_AFTER};

use super::*;
use crate::builds::BuildError;
use crate::ended::BuildNotes;
use crate::free_gate::Turned;

impl Team {
    fn end(&self, (server, job): &(&'static str, Job)) -> Result<Revision, BuildError> {
        let server = ServerId::parse(server).unwrap();
        block_on(self.builds().report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None))
    }

    fn state(&self, job: &Job) -> JobState {
        block_on(self.jobs.get(&job.id)).unwrap().unwrap().lease.state
    }

    /// Another holds the team's turn, and as many wait for it as may, until this is dropped.
    fn crowded<T>(&self, meanwhile: impl FnOnce() -> T) -> T {
        type Waits<'a> = Pin<Box<dyn Future<Output = Result<(), BillingStoreError>> + 'a>>;
        let (store, team) = (&self.world.store, &self.world.team);
        let turn = block_on(store.lock_billing(team)).unwrap();
        let mut cx = Context::from_waker(Waker::noop());
        let waiting: Vec<Waits<'_>> = (0..MOST_WAIT_FOR_BILLING)
            .map(|_| {
                let mut waits: Waits<'_> = Box::pin(async { store.lock_billing(team).await.map(drop) });
                assert!(waits.as_mut().poll(&mut cx).is_pending());
                waits
            })
            .collect();
        let answer = meanwhile();
        drop(waiting);
        block_on(store.unlock_billing(turn));
        answer
    }
}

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

/// What shop's and blog's reports come to, both sent while another holds the team's turn, and `meanwhile` done before it
/// is let go: each found its deploy building and no plan on before it waited.
fn both_wait_as(meanwhile: impl FnOnce(&Team, &Project)) -> [RevisionStatus; 2] {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    team.deploys(&blog, "main");
    let (both, builds) = ([team.taken(), team.taken()], team.builds());
    let turn = block_on(team.world.store.lock_billing(&team.world.team)).unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    let mut reports = both.each_ref().map(|(server, job)| {
        let (builds, server) = (&builds, ServerId::parse(server).unwrap());
        Box::pin(async move {
            builds.report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None).await.unwrap().status
        })
    });
    for report in &mut reports {
        assert!(report.as_mut().poll(&mut cx).is_pending(), "it waits for its turn");
    }
    block_on(team.world.store.unlock_billing(turn));
    let [first, second] = reports;
    let first = block_on(first);
    meanwhile(&team, &shop);
    [first, block_on(second)]
}

#[test]
fn a_deploy_is_judged_by_what_stands_once_it_has_its_turn() {
    const READY: RevisionStatus = RevisionStatus::Ready;
    assert_eq!(both_wait_as(|_, _| {}), [READY, RevisionStatus::Failed], "shop went live before it");
    assert_eq!(both_wait_as(|team, shop| team.deletes(shop)), [READY, READY], "nothing is live any more");
}

/// Two reports of blog's build on their way at once: the first ends it for want of a plan, and the second had found it
/// building, and the plan on, as the team paid just then. What it found is out of date.
#[test]
fn a_report_that_found_its_deploy_building_goes_by_what_became_of_it_since() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let id = team.deploys(&blog, "main");
    let [first, second] = [team.taken(), team.taken()];
    team.reports(&first, BuildEnd::Ready);
    let building = block_on(team.world.deployments.revision(&blog.id, &id)).unwrap();
    team.reports(&second, BuildEnd::Ready);
    let (builds, server) = (team.builds(), ServerId::parse(second.0).unwrap());
    let later = builds.take_report(&second.1, &server, BuildEnd::Ready, BuildNotes::default(), building);
    assert_eq!(block_on(later).unwrap().revision.status, RevisionStatus::Failed);
    assert_eq!((team.status(&blog, &id), team.production(&blog)), (wants_a_card(), None));
}

/// A gate whose team pays right after it has first said that a deploy is held back.
struct PaysMeanwhile<'a> {
    team: &'a Team,
    plan: Plan<'a>,
    paid: AtomicBool,
}

impl<'a> PlanGate for PaysMeanwhile<'a> {
    type Turn = <Plan<'a> as PlanGate>::Turn;

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        let held = self.plan.held(app).await;
        if matches!(held, Ok(Some(_))) && !self.paid.swap(true, Ordering::SeqCst) {
            self.team.world.checkout().unwrap();
            self.team.world.pay();
        }
        held
    }

    async fn turn(&self, app: &BranchApp) -> Result<Turned<Self::Turn>, PlanError> {
        self.plan.turn(app).await
    }

    async fn over(&self, turn: Self::Turn) {
        self.plan.over(turn).await;
    }

    async fn told(&self, app: &BranchApp, why: NeedsPlan) -> Result<(), PlanError> {
        self.plan.told(app, why).await
    }
}

/// The team paid as its server asked for work, and the deploy it had paid for was ended for want of a plan.
#[test]
fn a_team_that_pays_as_its_deploy_is_held_back_has_it_built() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let second = team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    let gate = PaysMeanwhile { team: &team, plan: team.world.plan(), paid: AtomicBool::new(false) };
    let builds = team.builds_of(gate);
    let handed = ["srv_a", "srv_b"].into_iter().find_map(|server| {
        let server = ServerId::parse(server).unwrap();
        block_on(builds.claim_for(&server, &team.world.team, true, &team.projects(), true)).unwrap().job
    });
    assert_eq!(handed.map(|job| job.kind.revision().clone()), Some(second.clone()));
    assert_eq!(team.status(&blog, &second), (RevisionStatus::Building, None));
}

/// While there is no turn to be had, a deploy the plan may hold back is neither built nor ended: it is asked for again.
#[test]
fn a_deploy_held_back_waits_while_the_teams_plan_is_being_written() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let second = team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!(team.crowded(|| team.asks("srv_a")), Claim::default());
    assert_eq!(team.status(&blog, &second), (RevisionStatus::Building, None));
    assert_eq!(team.asks("srv_a").ended.0.len(), 1);
    assert_eq!(team.status(&blog, &second), wants_a_card());
}

/// Nor is what a build server is to build ahead of it given up meanwhile.
#[test]
fn a_deploy_held_back_keeps_its_prebuild_while_the_teams_plan_is_being_written() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let deploy = block_on(team.builds().deploy(&blog, "main", None)).unwrap().1;
    team.reports(&team.taken(), BuildEnd::Ready);
    let ahead = block_on(team.builds().queue_ahead(&deploy)).unwrap().0;
    assert_eq!(team.crowded(|| team.asks("srv_a")), Claim::default());
    assert_eq!(team.state(&ahead), JobState::Queued);
}

/// More of a team's deploys end at once than may wait: the server is told to report again, and the job is still its to
/// report, so a build that was made is not lost.
#[test]
fn a_deploy_told_to_wait_is_reported_again_and_goes_live() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    let id = team.deploys(&shop, "main");
    let taken = team.taken();
    team.world.clock.advance(std::time::Duration::from_secs(25));
    assert_eq!(team.crowded(|| team.end(&taken)), Err(BuildError::Busy));
    assert_eq!(team.status(&shop, &id), (RevisionStatus::Building, None));
    // Five seconds of its lease were left: it has a whole one to come back in.
    team.world.clock.advance(std::time::Duration::from_secs(20));
    let still = matches!(team.state(&taken.1), JobState::Leased { server, .. } if server.as_str() == taken.0);
    assert!(still, "{:?}", team.state(&taken.1));
    assert_eq!(team.end(&taken).unwrap().status, RevisionStatus::Ready);
    assert_eq!((team.status(&shop, &id), team.production(&shop)), (LIVE, Some(id)));
}

/// The server that was told to report again never does: its lease runs out, and the deploy is built again.
#[test]
fn a_deploy_told_to_wait_that_is_not_reported_again_is_handed_out_again() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    let id = team.deploys(&shop, "main");
    let taken = team.taken();
    assert_eq!(team.crowded(|| team.end(&taken)), Err(BuildError::Busy));
    team.world.clock.advance(BuildPolicy::default().lease * 2);
    let again = team.taken();
    assert_eq!((&again.1.id, again.1.lease.attempts), (&taken.1.id, 2));
    team.reports(&again, BuildEnd::Ready);
    assert_eq!((team.status(&shop, &id), team.production(&shop)), (LIVE, Some(id)));
}

#[test]
fn a_checkout_asked_for_as_too_many_wait_is_told_to_ask_again() {
    let team = Team::new();
    assert_eq!(team.crowded(|| team.world.checkout()), Err(PlanError::Busy));
    assert_eq!(team.world.stripe.sessions_for(&team.world.team).len(), 0, "nothing was asked of Stripe");
    team.world.checkout().unwrap();
}

/// What was kept is shown, as when Stripe cannot be asked: a person looking at their plan waits for nobody.
#[test]
fn a_plan_looked_at_as_too_many_wait_is_shown_as_it_was_kept() {
    let team = Team::new();
    team.world.checkout().unwrap();
    team.world.pay();
    let shown = team.crowded(|| block_on(team.world.plan().show(&team.world.team))).unwrap();
    assert_eq!((shown.billing.standing.is_on(), shown.moved), (true, None));
}

/// The gate holds the first deploy it is asked of back, and cannot be asked of another.
#[derive(Default)]
struct Falters(AtomicBool);

impl PlanGate for Falters {
    type Turn = ();

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        match app.branch.as_str() {
            "main" => Ok(Some(NeedsPlan::FirstAppLive)),
            // It answers the first ask, and not the one in the team's turn, once main's deploy has ended.
            _ if !self.0.swap(true, Ordering::SeqCst) => Ok(Some(NeedsPlan::FirstAppLive)),
            _ => Err(PlanError::Unavailable("the database went away".to_owned())),
        }
    }

    async fn turn(&self, _: &BranchApp) -> Result<Turned<()>, PlanError> {
        Ok(Turned::default())
    }

    async fn over(&self, (): ()) {}

    async fn told(&self, _: &BranchApp, _: NeedsPlan) -> Result<(), PlanError> {
        Ok(())
    }
}

/// The deploy has ended, and nothing of it waits; the queue holds it until its team is told.
#[test]
fn a_deploy_held_back_by_a_claim_that_fails_is_handed_out_to_be_told_of() {
    let team = Team::new();
    let blog = team.world.project("prj_2", "blog");
    let held = team.deploys(&blog, "main");
    team.deploys(&blog, "feature/login");
    let server = ServerId::parse("srv_a").unwrap();
    let claim = team.builds_of(Falters::default());
    let failed =
        block_on(claim.claim_for(&server, &team.world.team, true, &team.projects(), true)).unwrap_err();
    assert!(matches!(failed.error, BuildError::Deploy(_)), "{failed:?}");
    assert_eq!(block_on(team.builds().expire()).unwrap(), Ended::default(), "another may be telling them");
    team.world.clock.advance(UNTOLD_AFTER);
    let ended = block_on(team.builds().expire()).unwrap();
    let said: Vec<_> = ended.0.iter().map(|revision| (revision.id.clone(), revision.status)).collect();
    assert_eq!(said, [(held, RevisionStatus::Failed)]);
    block_on(team.builds().let_go(&ended)).unwrap();
    team.world.clock.advance(UNTOLD_AFTER);
    assert_eq!(block_on(team.builds().expire()).unwrap(), Ended::default(), "told once");
}
