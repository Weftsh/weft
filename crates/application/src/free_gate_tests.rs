//! The one app a team has for free, held to as its deploys are handed out and as they end, and not only as they are
//! accepted: any number may be, before the first of them is live.

use std::task::{Context, Waker};

use weft_adapter_fakes::MemoryJobs;
use weft_domain::{Job, Revision, RevisionId, RevisionStatus, ServerLabel};

use super::*;
use crate::builds::{BuildPolicy, Builds, Claim};
use crate::ended::Ended;
use crate::free_gate::{PlanGate, Unbilled};

#[path = "free_gate_waiting_tests.rs"]
mod several_waiting;
#[path = "free_gate_turns_tests.rs"]
mod turns;
#[path = "free_gate_unread_tests.rs"]
mod unread;

const FIRST_APP_LIVE: &str =
    "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)";

/// A team with no card and two servers.
struct Team {
    world: World,
    jobs: MemoryJobs,
}

impl Team {
    fn new() -> Self {
        let team = Self { world: World::new(), jobs: MemoryJobs::default() };
        team.world.call_in("srv_a");
        team.world.call_in("srv_b");
        team
    }

    fn builds_of<G: PlanGate>(
        &self,
        gate: G,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, G> {
        let World { deployments, servers, ids, clock, .. } = &self.world;
        Builds { jobs: &self.jobs, deployments, servers, ids, clock, policy: BuildPolicy::default(), gate }
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Plan<'_>> {
        self.builds_of(self.world.plan())
    }

    /// A deploy as the API accepts one: only where the plan lets it be queued.
    fn deploys(&self, project: &Project, branch: &str) -> RevisionId {
        self.may_build().unwrap();
        block_on(self.builds().deploy(project, branch, None)).unwrap().0.id
    }

    fn asks(&self, server: &str) -> Claim {
        let server = ServerId::parse(server).unwrap();
        block_on(self.builds().claim_for(&server, &self.world.team, true, &self.projects(), true)).unwrap()
    }

    fn projects(&self) -> Vec<Project> {
        block_on(self.world.projects.list(&self.world.team)).unwrap()
    }

    /// The next job, handed to whichever of the servers it is for.
    fn taken(&self) -> (&'static str, Job) {
        ["srv_a", "srv_b"]
            .into_iter()
            .find_map(|s| Some((s, self.asks(s).job?)))
            .expect("a job for one of them")
    }

    fn reports(&self, (server, job): &(&'static str, Job), end: BuildEnd) -> Revision {
        let server = ServerId::parse(server).unwrap();
        block_on(self.builds().report(&job.id, &server, end, Vec::new(), None, None)).unwrap()
    }

    fn status(&self, project: &Project, id: &RevisionId) -> (RevisionStatus, Option<String>) {
        let revision = block_on(self.world.deployments.revision(&project.id, id)).unwrap().unwrap();
        (revision.status, revision.failure)
    }

    fn production(&self, project: &Project) -> Option<RevisionId> {
        block_on(self.world.deployments.alias(&project.id)).unwrap().current().cloned()
    }

    fn deletes(&self, project: &Project) {
        self.world.projects.forget_project(&self.world.team, &project.name).expect("it was there");
        self.world.deployments.forget_project(&project.id);
    }

    fn may_build(&self) -> Result<(), PlanError> {
        block_on(self.world.plan().may_build(&self.world.team))
    }
}

fn wants_a_card() -> (RevisionStatus, Option<String>) {
    (RevisionStatus::Failed, Some(FIRST_APP_LIVE.to_owned()))
}

const LIVE: (RevisionStatus, Option<String>) = (RevisionStatus::Ready, None);

/// A push to a repository three projects build, or a person deploying them before a server is connected.
#[test]
fn of_deploys_accepted_together_one_goes_live_without_a_card() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    let first = team.deploys(&shop, "main");
    let others = [(&shop, team.deploys(&shop, "feature/login")), (&blog, team.deploys(&blog, "main"))];
    team.reports(&team.taken(), BuildEnd::Ready);
    let claim = team.asks("srv_a");
    assert_eq!((claim.job, claim.ended.0.len()), (None, 2), "nothing of them is built");
    assert_eq!(team.asks("srv_b"), Claim::default(), "said once");
    assert_eq!((team.status(&shop, &first), team.production(&shop)), (LIVE, Some(first)));
    for (project, held) in others {
        assert_eq!(team.status(project, &held), wants_a_card(), "{held}");
    }
    assert_eq!(team.production(&blog), None);
    assert_eq!(
        team.world.logged(),
        ["held back a deploy of main of blog", "held back a deploy of feature/login of shop"]
    );
}

#[test]
fn of_two_first_apps_that_end_together_one_goes_live() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    let (first, second) = (team.deploys(&shop, "main"), team.deploys(&blog, "main"));
    let both = [team.taken(), team.taken()];
    for taken in &both {
        team.reports(taken, BuildEnd::Ready);
    }
    // An answer lost on its way back is asked for again.
    for taken in &both {
        team.reports(taken, BuildEnd::Ready);
    }
    assert_eq!((team.status(&shop, &first), team.production(&shop)), (LIVE, Some(first)));
    assert_eq!((team.status(&blog, &second), team.production(&blog)), (wants_a_card(), None));
    assert_eq!(team.world.logged(), ["held back a deploy of main of blog"], "said once");
    // What was said of a deploy stands: only a new one takes the place a deleted app leaves.
    team.deletes(&shop);
    team.reports(&both[1], BuildEnd::Ready);
    assert_eq!((team.status(&blog, &second), team.production(&blog)), (wants_a_card(), None));
}

/// Each deploy is judged and put live in one turn of its team's: were two judged before either is live, both would be.
#[test]
fn deploys_that_end_wait_for_one_another() {
    let team = Team::new();
    for (id, name) in [("prj_1", "shop"), ("prj_2", "blog")] {
        team.deploys(&team.world.project(id, name), "main");
    }
    let (both, builds) = ([team.taken(), team.taken()], team.builds());
    let turn = block_on(team.world.store.lock_billing(&team.world.team)).unwrap();
    let mut ends = both.map(|(server, job)| {
        let builds = &builds;
        Box::pin(async move {
            let server = ServerId::parse(server).unwrap();
            builds.report(&job.id, &server, BuildEnd::Ready, Vec::new(), None, None).await.unwrap().status
        })
    });
    let mut cx = Context::from_waker(Waker::noop());
    for end in &mut ends {
        assert!(end.as_mut().poll(&mut cx).is_pending(), "it waits for its turn");
    }
    block_on(team.world.store.unlock_billing(turn));
    let ended = ends.map(block_on);
    assert_eq!(ended, [RevisionStatus::Ready, RevisionStatus::Failed]);
}

/// A person who pushes twice before the first build ends sees the second push live, as ever.
#[test]
fn a_deploy_of_the_first_app_queued_before_it_was_live_goes_live_too() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    let ids = [team.deploys(&shop, "main"), team.deploys(&shop, "main")];
    for id in ids {
        team.reports(&team.taken(), BuildEnd::Ready);
        assert_eq!((team.status(&shop, &id), team.production(&shop)), (LIVE, Some(id)));
    }
}

#[test]
fn a_build_that_fails_leaves_the_free_app_to_the_next() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let second = team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Failed("`npm run build` exited with 1".to_owned()));
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!((team.status(&blog, &second), team.production(&blog)), (LIVE, Some(second)));
}

#[test]
fn on_the_plan_every_deploy_accepted_goes_live() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let second = team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    team.world.checkout().unwrap();
    team.world.pay();
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!(team.status(&blog, &second), LIVE);
    assert_eq!(team.deploys(&blog, "feature/login"), team.taken().1.kind.revision().clone());
}

/// One app at a time, not one for good: the place comes back with the app that held it.
#[test]
fn deleting_the_free_app_makes_room_for_another() {
    let team = Team::new();
    let refused = Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive));
    let apps = [("prj_1", "shop"), ("prj_2", "blog"), ("prj_3", "docs")];
    for project in apps.map(|(id, name)| team.world.project(id, name)) {
        let id = team.deploys(&project, "main");
        team.reports(&team.taken(), BuildEnd::Ready);
        assert_eq!((team.status(&project, &id), team.production(&project)), (LIVE, Some(id)));
        assert_eq!(team.may_build(), refused, "{} is live", project.name);
        team.deletes(&project);
        assert_eq!(team.may_build(), Ok(()), "{} is gone", project.name);
        assert_eq!(block_on(team.world.plan().show(&team.world.team)).unwrap().may_deploy, Ok(()));
    }
}

/// A stopped app keeps its place, its memory and its price, so stopping one makes no room for another.
#[test]
fn stopping_the_free_app_makes_no_room_for_another() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    team.deploys(&shop, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    let runs = team.world.projects.forget_project(&team.world.team, &shop.name).unwrap();
    let stopped = weft_testkit::stopped_project().stopped;
    block_on(team.world.projects.create(Project { stopped, ..runs })).unwrap();
    assert_eq!(team.may_build(), Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)));
    assert_eq!(live_apps(&team), ["main"]);
}

/// A deploy still waiting when the app that was live is deleted takes its place.
#[test]
fn a_deploy_accepted_before_the_free_app_was_deleted_goes_live_after() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "main");
    let second = team.deploys(&blog, "main");
    let both = [team.taken(), team.taken()];
    team.reports(&both[0], BuildEnd::Ready);
    team.deletes(&shop);
    team.reports(&both[1], BuildEnd::Ready);
    assert_eq!((team.status(&blog, &second), team.production(&blog)), (LIVE, Some(second)));
    assert_eq!(team.may_build(), Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)));
}

/// What a team had live before it was held to one stays live, moves and comes back: only what is new waits.
#[test]
fn a_team_past_the_allowance_already_loses_nothing() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    let commit = "abc1230000000000000000000000000000000000";
    let mut live = Vec::new();
    for project in [&shop, &blog] {
        let before = team.builds_of(Unbilled);
        let (revision, _) = block_on(before.deploy(project, "main", Some(commit.to_owned()))).unwrap();
        let (server, job) = ["srv_a", "srv_b"]
            .into_iter()
            .find_map(|server| {
                let on = ServerId::parse(server).unwrap();
                Some((server, block_on(before.claim(&on, &team.world.team, &team.projects())).unwrap()?))
            })
            .unwrap();
        let on = ServerId::parse(server).unwrap();
        block_on(before.report(&job.id, &on, BuildEnd::Ready, Vec::new(), None, None)).unwrap();
        live.push((project, revision.id, server));
    }
    for (project, id, server) in &live {
        assert_eq!((team.status(project, id), team.production(project)), (LIVE, Some(id.clone())));
        // A server that lost its disk builds it again.
        let on = ServerId::parse(server).unwrap();
        block_on(team.builds().rebuild(&team.projects(), project, id, &on, "folder", false))
            .unwrap()
            .expect("a rebuild is queued");
        let claim = team.asks(server);
        assert_eq!((claim.job.map(|job| job.kind.name()), claim.ended), (Some("rebuild"), Ended::default()));
    }
    assert_eq!(team.may_build(), Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)));
}

/// `srv_build` builds for `srv_a` and `srv_b`.
fn with_a_build_server(team: &Team) {
    let build = ServerId::parse("srv_build").unwrap();
    let report = AgentReport { builds_ahead: true, ..AgentReport::new("0.1.0", Some(4096)) };
    let (servers, of) = (&team.world.servers, &team.world.team);
    block_on(servers.seen(&build, of, &report, team.world.clock.now())).unwrap();
    block_on(servers.label(of, &build, ServerLabel::parse_set("build").unwrap())).unwrap();
    for server in ["srv_a", "srv_b"] {
        let labels = ServerLabel::parse_set("prod,preview").unwrap();
        block_on(servers.label(of, &ServerId::parse(server).unwrap(), labels)).unwrap();
    }
}

/// A build server is not given work that comes to nothing.
#[test]
fn a_deploy_held_back_is_not_built_ahead() {
    let team = Team::new();
    with_a_build_server(&team);
    let blog = team.world.project("prj_2", "blog");
    let held = team.deploys(&blog, "main");
    team.world.live();
    let claim = team.asks("srv_a");
    assert_eq!((claim.job, claim.queued_ahead, claim.ended.0.len()), (None, false, 1));
    assert_eq!(team.status(&blog, &held), wants_a_card());
}

/// Nor does a build server at work on it already put off its end.
#[test]
fn a_deploy_held_back_ends_at_once_while_a_build_server_holds_its_prebuild() {
    let team = Team::new();
    with_a_build_server(&team);
    let blog = team.world.project("prj_2", "blog");
    let held = team.deploys(&blog, "main");
    assert!(["srv_a", "srv_b"].into_iter().any(|server| team.asks(server).queued_ahead));
    assert!(team.asks("srv_build").job.is_some_and(|job| job.kind.is_ahead()), "it is at work on it");
    team.world.live();
    let claim = team.asks("srv_a");
    assert_eq!((claim.job, claim.ended.0.len()), (None, 1));
    assert_eq!(team.status(&blog, &held), wants_a_card());
}

fn removes(team: &Team, project: &Project, branch: &str) {
    let removed = weft_domain::Removed { at: Timestamp::from_millis(1), by: "ada".to_owned() };
    block_on(team.world.deployments.remove_branch(&project.id, branch, None, removed)).unwrap();
}

fn live_apps(team: &Team) -> Vec<String> {
    let live = block_on(team.world.plan().live_apps(&team.world.team)).unwrap();
    live.into_iter().map(|app| app.branch).collect()
}

/// As a deleted project does (`Delete` in `specs/tla/FreeGate.tla`), and deployed again it is one app, not two.
#[test]
fn removing_the_free_apps_preview_makes_room_for_another_until_it_is_deployed_again() {
    let team = Team::new();
    let (shop, blog) = (team.world.project("prj_1", "shop"), team.world.project("prj_2", "blog"));
    team.deploys(&shop, "feature/login");
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!(live_apps(&team), ["feature/login"]);
    removes(&team, &shop, "feature/login");
    assert_eq!((live_apps(&team), team.may_build()), (Vec::new(), Ok(())));
    let other = team.deploys(&blog, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    assert_eq!((team.status(&blog, &other), live_apps(&team)), (LIVE, vec!["main".to_owned()]));
    team.deletes(&blog);
    let again = [team.deploys(&shop, "feature/login"), team.deploys(&shop, "feature/login")];
    for id in again {
        team.reports(&team.taken(), BuildEnd::Ready);
        assert_eq!((team.status(&shop, &id), live_apps(&team)), (LIVE, vec!["feature/login".to_owned()]));
    }
}

#[test]
fn a_removed_deployment_that_production_serves_is_still_the_free_app() {
    let team = Team::new();
    let shop = team.world.project("prj_1", "shop");
    let id = team.deploys(&shop, "main");
    team.reports(&team.taken(), BuildEnd::Ready);
    removes(&team, &shop, "main");
    assert_eq!(team.production(&shop), Some(id));
    assert_eq!(live_apps(&team), ["main"]);
    assert_eq!(team.may_build(), Err(PlanError::NeedsPlan(NeedsPlan::FirstAppLive)));
}
