//! What shop's production serves does not read back, as a row a later release wrote does not to this one during a
//! rollout, and a deployment of shop was removed: whether that one is live still, as production, is not known. A deploy
//! waits where the plan's answer hangs on it, and only there.

use weft_domain::{BranchApp, JobState, NeedsPlan};
use weft_ports::{JobQueue, UNTOLD_AFTER};

use super::*;
use crate::builds::BuildError;
use crate::free_gate::Turned;
use crate::live_apps::Held;

const WAITS: (RevisionStatus, Option<String>, JobState, u32) =
    (RevisionStatus::Building, None, JobState::Queued, 0);

fn state(team: &Team, job: &Job) -> JobState {
    block_on(team.jobs.get(&job.id)).unwrap().unwrap().lease.state
}

impl Team {
    /// A deploy accepted before the plan would have refused it.
    fn queues(&self, project: &Project, branch: &str) -> RevisionId {
        block_on(self.builds().deploy(project, branch, None)).unwrap().0.id
    }

    /// How the deploy `id` of `project` stands, and its job.
    fn stands(&self, project: &Project, id: &RevisionId) -> (RevisionStatus, Option<String>, JobState, u32) {
        let waiting =
            block_on(self.jobs.waiting(std::slice::from_ref(&project.id), self.world.clock.now())).unwrap();
        let job = waiting.into_iter().find(|job| job.kind.revision() == id).expect("its job waits").lease;
        let (status, failure) = self.status(project, id);
        (status, failure, job.state, job.attempts)
    }

    fn claims_by<G: PlanGate>(&self, gate: G) -> Result<Claim, String> {
        let server = ServerId::parse("srv_a").unwrap();
        let claimed = self.builds_of(gate);
        let claimed = block_on(claimed.claim_for(&server, &self.world.team, true, &self.projects(), true));
        claimed.map_err(|failed| {
            assert!(matches!(failed.error, BuildError::Deploy(_)), "{failed:?}");
            failed.error.to_string()
        })
    }

    /// Whether the plan's page says that a new deploy goes ahead.
    fn shown(&self) -> Result<Result<(), NeedsPlan>, PlanError> {
        block_on(self.world.plan().show(&self.world.team)).map(|shown| shown.may_deploy)
    }

    /// Why the report that `taken` is built is refused.
    fn fails_to_report(&self, (server, job): &(&'static str, Job)) -> String {
        let server = ServerId::parse(server).unwrap();
        let said = block_on(self.builds().report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None));
        said.unwrap_err().to_string()
    }

    /// What production serves of `project` was removed, and is served still: the team's one live app.
    fn serves_one_removed(&self, project: &Project) {
        self.reports(&self.taken(), BuildEnd::Ready);
        removes(self, project, "main");
    }
}

#[test]
fn where_another_app_is_live_its_deploy_is_built_and_only_one_of_the_removed_branch_waits() {
    let team = Team::new();
    let [shop, blog, docs] = [("prj_1", "shop"), ("prj_2", "blog"), ("prj_3", "docs")]
        .map(|(id, name)| team.world.project(id, name));
    team.deploys(&shop, "feature/login");
    team.reports(&team.taken(), BuildEnd::Ready);
    removes(&team, &shop, "feature/login");
    team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    let hangs = team.queues(&shop, "feature/login");
    let (held, next) = (team.queues(&docs, "main"), team.queues(&blog, "main"));
    team.world.deployments.unread_alias(&shop.id, true);
    let claims = [team.asks("srv_a"), team.asks("srv_b")];
    let handed: Vec<_> = claims.iter().filter_map(|claim| claim.job.as_ref()).collect();
    assert_eq!(handed.iter().map(|job| job.kind.revision()).collect::<Vec<_>>(), [&next]);
    let taken = if claims[0].job.is_some() { "srv_a" } else { "srv_b" };
    team.reports(&(taken, handed[0].clone()), BuildEnd::Ready);
    assert_eq!((team.status(&blog, &next), team.production(&blog)), (LIVE, Some(next)));
    assert_eq!(team.status(&docs, &held), wants_a_card(), "blog is live, whatever shop serves");
    assert_eq!(team.stands(&shop, &hangs), WAITS);
    team.world.deployments.unread_alias(&shop.id, false);
    team.asks("srv_a");
    assert_eq!(team.status(&shop, &hangs), wants_a_card(), "production serves nothing of shop");
}

#[test]
fn where_nothing_else_is_live_the_others_wait_and_a_deploy_of_that_app_is_built() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let hangs = team.deploys(&blog, "main");
    team.serves_one_removed(&shop);
    let next = team.queues(&shop, "main");
    team.world.deployments.unread_alias(&shop.id, true);
    let taken = team.taken();
    assert_eq!(taken.1.kind.revision(), &next, "live or not, shop's main goes on");
    assert_eq!((team.asks("srv_a"), team.asks("srv_b")), (Claim::default(), Claim::default()));
    assert_eq!(team.stands(&blog, &hangs), WAITS);
    let failed = team.fails_to_report(&taken);
    assert!(failed.contains("a row in `aliases` does not read back"), "{failed}");
    assert_eq!(team.status(&shop, &next), LIVE, "built once: only what production serves waits for the row");
    team.asks("srv_a");
    assert_eq!(team.status(&blog, &hangs), wants_a_card(), "shop is live now, whatever the row says");
    team.world.deployments.unread_alias(&shop.id, false);
    team.world.clock.advance(UNTOLD_AFTER);
    let ended = block_on(team.builds().expire()).unwrap();
    assert!(ended.0.iter().any(|revision| revision.id == next));
    assert_eq!(team.production(&shop), Some(next));
}

/// Its build began before the row went unread: it is neither live nor ended on a guess, and is judged once the row reads.
#[test]
fn a_deploy_that_was_built_is_not_live_while_whether_it_may_be_hangs_on_the_row() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    let hangs = team.deploys(&blog, "main");
    let taken = team.taken();
    team.deploys(&shop, "main");
    team.serves_one_removed(&shop);
    team.world.deployments.unread_alias(&shop.id, true);
    let failed = team.fails_to_report(&taken);
    assert!(failed.contains("does not read back"), "{failed}");
    assert_eq!(team.status(&blog, &hangs), (RevisionStatus::Building, None));
    team.world.deployments.unread_alias(&shop.id, false);
    team.reports(&taken, BuildEnd::Ready);
    assert_eq!(team.status(&blog, &hangs), wants_a_card());
}

/// The prebuild of a deploy that waits is neither built nor given up, whichever server asks.
#[test]
fn the_prebuild_of_a_deploy_that_waits_stays_as_it_was() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let hangs = team.deploys(&blog, "main");
    team.serves_one_removed(&shop);
    let ahead = block_on(team.builds().deploy(&blog, "main", None)).unwrap().1;
    let ahead = block_on(team.builds().queue_ahead(&ahead)).unwrap().0;
    with_a_build_server(&team);
    team.world.deployments.unread_alias(&shop.id, true);
    for server in ["srv_a", "srv_b", "srv_build"] {
        assert_eq!(team.asks(server), Claim::default(), "{server}");
    }
    assert_eq!(state(&team, &ahead), JobState::Queued);
    assert_eq!(team.stands(&blog, &hangs), WAITS);
    team.world.deployments.unread_alias(&shop.id, false);
    assert_eq!(team.claims_by(UnreadMeanwhile(&team, team.world.plan(), &shop)), Ok(Claim::default()));
    assert_eq!(state(&team, &ahead), JobState::Queued, "nor in its turn");
}

/// The plan, which stops reading what shop's production serves once it has first been asked.
struct UnreadMeanwhile<'a>(&'a Team, Plan<'a>, &'a Project);

impl<'a> PlanGate for UnreadMeanwhile<'a> {
    type Turn = <Plan<'a> as PlanGate>::Turn;

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        self.1.held(app).await
    }

    async fn held_among(&self, team: &TeamId, apps: &[BranchApp]) -> Result<Held, PlanError> {
        let held = self.1.held_among(team, apps).await;
        self.0.world.deployments.unread_alias(&self.2.id, true);
        held
    }

    async fn turn(&self, app: &BranchApp) -> Result<Turned<Self::Turn>, PlanError> {
        self.1.turn(app).await
    }

    async fn over(&self, turn: Self::Turn) {
        self.1.over(turn).await;
    }

    async fn told(&self, app: &BranchApp, why: NeedsPlan) -> Result<(), PlanError> {
        self.1.told(app, why).await
    }
}

#[test]
fn a_deploy_held_back_waits_where_it_cannot_be_judged_again_in_its_turn() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let held = team.deploys(&blog, "main");
    team.serves_one_removed(&shop);
    assert_eq!(team.claims_by(UnreadMeanwhile(&team, team.world.plan(), &shop)), Ok(Claim::default()));
    assert_eq!(team.stands(&blog, &held), WAITS);
    team.world.deployments.unread_alias(&shop.id, false);
    assert_eq!(team.asks("srv_a").ended.0.len(), 1, "its turn was given back");
    assert_eq!(team.status(&blog, &held), wants_a_card());
}

#[test]
fn a_store_that_does_not_answer_fails_the_claim_and_ends_nothing() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let held = team.deploys(&blog, "main");
    team.serves_one_removed(&shop);
    team.world.deployments.fail_reads(true);
    let failed = team.claims_by(team.world.plan()).unwrap_err();
    assert!(failed.contains("the connection was lost"), "{failed}");
    team.world.deployments.fail_reads(false);
    assert_eq!(team.stands(&blog, &held), WAITS);
}

/// That another app is live says it all, and a deploy that was built goes live as it would (mended for the claim of a
/// build, #1642): `where_another_app_is_live_its_deploy_is_built_and_only_one_of_the_removed_branch_waits`.
#[test]
fn where_another_app_is_live_the_plan_says_what_it_would_with_every_row_read() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    team.serves_one_removed(&shop);
    // Accepted before shop was live, and live since its team had a card for a while.
    let blogs = team.queues(&blog, "main");
    let unbilled = team.builds_of(Unbilled);
    let ended = unbilled.deployments();
    block_on(ended.finish(&blog.id, &blogs, BuildEnd::Ready, Vec::new(), None, None)).unwrap();
    for unread in [false, true] {
        team.world.deployments.unread_alias(&shop.id, unread);
        assert_eq!(team.may_build(), Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)), "{unread}");
        assert_eq!(team.shown().unwrap(), Err(NeedsPlan::FirstAppLive), "{unread}");
    }
}

/// It is judged again as its build starts and as it goes live, which the tests above hold.
#[test]
fn where_the_plan_hangs_on_the_row_a_new_deploy_is_accepted_and_the_page_shows() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    team.deploys(&shop, "main");
    team.serves_one_removed(&shop);
    let refused = Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive));
    assert_eq!(team.may_build(), refused);
    team.world.deployments.unread_alias(&shop.id, true);
    assert_eq!((team.may_build(), team.shown().unwrap()), (Ok(()), Ok(())));
    team.world.deployments.unread_alias(&shop.id, false);
    assert_eq!((team.may_build(), team.shown().unwrap()), (refused, Err(NeedsPlan::FirstAppLive)));
}

#[test]
fn a_store_that_does_not_answer_fails_a_new_deploy_and_the_plans_page() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    team.deploys(&shop, "main");
    team.serves_one_removed(&shop);
    team.world.deployments.fail_reads(true);
    for failed in [team.may_build().unwrap_err(), team.shown().unwrap_err()] {
        assert!(failed.to_string().contains("the connection was lost"), "{failed}");
    }
}
