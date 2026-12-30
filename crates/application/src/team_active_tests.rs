use std::sync::Mutex;

use weft_adapter_fakes::{
    ManualClock, MemoryAbuse, MemoryBilling, MemoryDeployments, MemoryIdempotency, MemoryProjects,
    MemoryServers,
};
use weft_domain::{
    AccessPolicy, AgentReport, FreezePolicy, Placement, PlanStanding, ProductionAlias, Project, ProjectId,
    ProjectSlug, RepoRef, RevisionStatus, Standing, TeamBilling,
    abuse::{Takedown, TakenDownBy},
};
use weft_testkit::{block_on, deployment_store::revision};

use super::*;

/// Noon on some day in UTC, as milliseconds since the epoch.
const NOON: u64 = 20_446 * 86_400_000 + 43_200_000;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[derive(Default)]
struct World {
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    reports: MemoryAbuse,
    billing: MemoryBilling,
    claims: MemoryIdempotency,
}

type Heard = Result<Option<Active>, TeamActiveError>;

fn has(live_apps: usize, servers: usize, paying: bool) -> Heard {
    Ok(Some(Active { live_apps, servers, paying }))
}

/// What a pass does with one team alone: a look at every team, and then the taking of this one's day.
impl<C: Clock>
    TeamActive<
        '_,
        MemoryProjects,
        MemoryDeployments,
        MemoryServers,
        MemoryAbuse,
        MemoryBilling,
        MemoryIdempotency,
        C,
    >
{
    async fn teams(&self) -> Result<BTreeSet<TeamId>, TeamActiveError> {
        Ok(self.look().await?.into_keys().collect())
    }

    async fn claim(&self, team: &TeamId) -> Heard {
        let Some(active) = self.look().await?.remove(team) else { return Ok(None) };
        Ok(self.take(team).await?.then_some(active))
    }
}

impl World {
    /// A control plane on these stores at `clock`, that bills or does not.
    fn plane<'a, C: Clock>(
        &'a self,
        clock: &'a C,
        bills: bool,
    ) -> TeamActive<
        'a,
        MemoryProjects,
        MemoryDeployments,
        MemoryServers,
        MemoryAbuse,
        MemoryBilling,
        MemoryIdempotency,
        C,
    > {
        TeamActive {
            projects: &self.projects,
            deployments: &self.deployments,
            servers: &self.servers,
            reports: &self.reports,
            billing: bills.then_some(&self.billing),
            claims: &self.claims,
            clock,
        }
    }

    /// What `of` is said to have at `at`, on a control plane that bills.
    fn at(&self, at: u64, of: &str) -> Heard {
        block_on(self.plane(&ManualClock::at(at), true).claim(&team(of)))
    }

    /// A project of `of`, with a build in production if `live`.
    fn project(&self, of: &str, name: &str, live: bool, change: impl Fn(&mut Project)) -> ProjectId {
        let id = ProjectId::parse(&format!("prj_{name}")).unwrap();
        let mut project = Project {
            id: id.clone(),
            team: team(of),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
            root: None,
            access: AccessPolicy::default(),
            freeze: FreezePolicy::default(),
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
        };
        change(&mut project);
        block_on(self.projects.create(project)).unwrap();
        if live {
            let build = revision(&format!("rev_{name}"), id.as_str(), RevisionStatus::Ready, 1);
            let alias = ProductionAlias::from_parts(Some(build.id.clone()), Vec::new(), 1, 1, false);
            block_on(self.deployments.add_revision(build)).unwrap();
            block_on(self.deployments.save_alias(&id, &alias, 0)).unwrap();
        }
        id
    }

    /// A server of `of` that last called at `at`.
    fn calls(&self, of: &str, id: &str, at: u64) {
        let report = AgentReport::new("0.1.0", Some(4_096));
        block_on(self.servers.seen(&server(id), &team(of), &report, Timestamp::from_millis(at))).unwrap();
    }

    fn place(&self, project: &ProjectId, environment: EnvTarget, on: &str) {
        let placement = Placement {
            project: project.clone(),
            environment,
            server: server(on),
            memory_mb: 256,
            placed_at: Timestamp::from_millis(NOON),
        };
        assert_eq!(block_on(self.servers.place(placement.clone())), Ok(Some(placement)));
    }

    fn retire(&self, id: &str) {
        let id = server(id);
        let stood = self.servers.stand(&id, Standing::Active, Standing::Draining, false);
        assert_eq!(block_on(stood), Ok(true));
        assert_eq!(block_on(self.servers.retire(&id)), Ok(true));
    }

    fn plan(&self, of: &str, standing: PlanStanding) {
        let mut billing = TeamBilling::new(team(of));
        (billing.subscription, billing.standing) = (Some(format!("sub_{of}")), standing);
        let held = block_on(self.billing.lock_billing(&team(of))).unwrap();
        block_on(self.billing.save_billing(&held, &billing)).unwrap();
    }
}

#[test]
fn a_team_is_given_once_a_day_however_many_control_planes_look() {
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    world.project("team_a", "shop", true, |_| {});
    assert_eq!(world.at(NOON, "team_a"), has(1, 1, false));
    assert_eq!(world.at(NOON, "team_a"), Ok(None), "another control plane, or this one started again");
    assert_eq!(world.at(NOON + 11 * 3_600_000, "team_a"), Ok(None), "the same day in UTC");
    assert_eq!(world.at(NOON + 12 * 3_600_000, "team_a"), has(1, 1, false), "the next");
}

/// Its first look finds it before midnight and its second after: `late` in `specs/tla/TeamActive.tla`.
#[test]
fn a_day_taken_just_before_midnight_is_not_said_after_it() {
    /// A clock that stands before midnight for `before` readings, and after it from then on.
    #[derive(Debug)]
    struct Midnight(Mutex<usize>);
    impl Clock for Midnight {
        fn now(&self) -> Timestamp {
            let mut before = self.0.lock().unwrap();
            let past = *before == 0;
            *before = before.saturating_sub(1);
            Timestamp::from_millis(NOON + 43_200_000 - u64::from(!past))
        }
    }
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    world.project("team_a", "shop", true, |_| {});
    // Two readings: as the servers are read, and as the day is taken.
    let clock = Midnight(Mutex::new(2));
    let plane = world.plane(&clock, true);
    assert_eq!(block_on(plane.claim(&team("team_a"))), Ok(None), "its day is over");
    assert_eq!(block_on(plane.claim(&team("team_a"))), has(1, 1, false), "and the new one is its own");
    assert_eq!(block_on(plane.claim(&team("team_a"))), Ok(None));
}

#[test]
fn counts_what_is_in_production_private_worker_only_and_frozen_and_not_what_is_stopped_or_taken_down() {
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    world.project("team_a", "shop", true, |_| {});
    world.project("team_a", "hidden", true, |p| p.access.private = true);
    world.project("team_a", "worker", true, |p| p.worker_only = true);
    world.project("team_a", "new", false, |_| {});
    world.project("team_b", "theirs", true, |_| {});
    let stopped = weft_testkit::stopped_project().stopped;
    world.project("team_a", "halted", true, |p| p.stopped = stopped.clone());
    world.project("team_c", "alone", true, |p| p.stopped = stopped.clone());
    world.calls("team_c", "srv_3", NOON);
    let bad = world.project("team_a", "bad", true, |_| {});
    let takedown = Takedown {
        project: bad,
        by: TakenDownBy::Operator,
        reason: "Phishing".to_owned(),
        at: Timestamp::from_millis(NOON),
    };
    block_on(world.reports.take_down(&takedown)).unwrap();
    assert_eq!(world.at(NOON, "team_a"), has(3, 1, false));
    assert_eq!(world.at(NOON, "team_c"), Ok(None), "all it has is stopped");
}

/// What a project deployed before only grows, so only what its alias serves is asked for: a build that is ready counts
/// nowhere by itself, and neither does an alias whose build is not there.
#[test]
fn an_app_counts_by_what_its_alias_serves_and_not_by_what_it_ever_built() {
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    let shop = world.project("team_a", "shop", false, |_| {});
    let build = |id: &str| revision(id, shop.as_str(), RevisionStatus::Ready, 1);
    block_on(world.deployments.add_revision(build("rev_ready"))).unwrap();
    assert_eq!(world.at(NOON, "team_a"), Ok(None), "ready, and not in production");
    let gone = ProductionAlias::from_parts(Some(build("rev_gone").id), Vec::new(), 1, 1, false);
    block_on(world.deployments.save_alias(&shop, &gone, 0)).unwrap();
    assert_eq!(world.at(NOON, "team_a"), Ok(None), "its alias serves a build that is not there");
    block_on(world.deployments.add_revision(build("rev_gone"))).unwrap();
    assert_eq!(world.at(NOON, "team_a"), has(1, 1, false));
}

#[test]
fn an_app_counts_only_while_the_server_it_is_placed_on_calls_and_is_not_retired() {
    let world = World::default();
    let day = 24 * 3_600_000;
    world.calls("team_a", "srv_off", NOON - 1);
    world.calls("team_a", "srv_gone", NOON);
    world.calls("team_a", "srv_on", NOON);
    let shop = world.project("team_a", "shop", true, |_| {});
    world.place(&shop, EnvTarget::Production, "srv_off");
    let blog = world.project("team_a", "blog", true, |_| {});
    world.place(&blog, EnvTarget::Preview, "srv_off");
    world.retire("srv_gone");
    assert_eq!(world.at(NOON, "team_a"), has(2, 2, false), "the blog's production is placed nowhere");
    world.calls("team_a", "srv_on", NOON + 1);
    assert_eq!(world.at(NOON + day, "team_a"), has(1, 2, false), "the shop's server is off for over a day");
    assert_eq!(world.at(NOON + 2 * day, "team_a"), Ok(None), "and now every server is");
}

#[test]
fn a_team_whose_plan_is_on_is_given_without_an_app_and_only_where_plans_are_billed() {
    let world = World::default();
    let clock = ManualClock::at(NOON);
    for (of, standing) in [
        ("team_active", PlanStanding::Active),
        ("team_due", PlanStanding::PastDue),
        ("team_ended", PlanStanding::Lapsed),
    ] {
        world.plan(of, standing);
    }
    let unbilled = world.plane(&clock, false);
    assert_eq!(block_on(unbilled.teams()), Ok(BTreeSet::new()));
    assert_eq!(block_on(unbilled.claim(&team("team_active"))), Ok(None));
    let teams = block_on(world.plane(&clock, true).teams()).unwrap();
    assert!(teams.contains(&team("team_active")) && teams.contains(&team("team_due")), "{teams:?}");
    assert_eq!(world.at(NOON, "team_active"), has(0, 0, true));
    assert_eq!(world.at(NOON, "team_due"), has(0, 0, true));
    assert_eq!(world.at(NOON, "team_ended"), Ok(None));
}

#[test]
fn a_team_with_nothing_live_keeps_its_day_for_when_it_has() {
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    world.project("team_a", "new", false, |_| {});
    assert_eq!(world.at(NOON, "team_a"), Ok(None));
    world.project("team_a", "shop", true, |_| {});
    assert_eq!(world.at(NOON + 1, "team_a"), has(1, 1, false), "later the same day");
}

/// Both looked before either took: the look finds the day free for both, and only the taking tells them apart.
#[test]
fn of_two_control_planes_that_both_found_a_day_free_one_takes_it() {
    let world = World::default();
    world.calls("team_a", "srv_1", NOON);
    world.project("team_a", "shop", true, |_| {});
    let (a, clock) = (team("team_a"), ManualClock::at(NOON));
    let (one, other) = (world.plane(&clock, true), world.plane(&clock, true));
    assert_eq!(block_on(one.teams()), Ok(BTreeSet::from([a.clone()])));
    assert_eq!(block_on(other.teams()), Ok(BTreeSet::from([a.clone()])));
    assert_eq!(block_on(one.take(&a)), Ok(true));
    assert_eq!(block_on(other.take(&a)), Ok(false));
    assert_eq!(block_on(other.look()), Ok(BTreeMap::new()), "and from then on nobody asks");
}

#[test]
fn what_one_team_has_changes_nothing_in_what_is_said_of_another() {
    let world = World::default();
    let clock = ManualClock::at(NOON);
    let said = |of: &str| block_on(world.plane(&clock, true).look()).unwrap().remove(&team(of));
    let ours = Some(Active { live_apps: 1, servers: 1, paying: false });
    world.calls("team_a", "srv_a", NOON);
    world.project("team_a", "shop", true, |_| {});
    assert_eq!(said("team_a"), ours);

    world.calls("team_b", "srv_off", NOON - 2 * 24 * 3_600_000);
    let blog = world.project("team_b", "blog", true, |_| {});
    assert_eq!(said("team_b"), None, "team_a's server calls, and none of its own does");
    world.place(&blog, EnvTarget::Production, "srv_a");
    assert_eq!(said("team_b"), None, "not on another team's server either");
    world.calls("team_b", "srv_b", NOON);
    world.project("team_b", "docs", true, |_| {});
    let bad = world.project("team_b", "bad", true, |_| {});
    let by = TakenDownBy::Operator;
    let takedown = Takedown { project: bad, by, reason: String::new(), at: Timestamp::from_millis(NOON) };
    block_on(world.reports.take_down(&takedown)).unwrap();
    world.plan("team_b", PlanStanding::Active);
    assert_eq!(said("team_b"), Some(Active { live_apps: 1, servers: 2, paying: true }));
    assert_eq!(said("team_a"), ours);
}

/// One read is for every team, so one that fails leaves them all to the next look, half an hour later.
#[test]
fn a_read_that_fails_takes_no_teams_day_and_the_next_look_hears_of_every_team() {
    let world = World::default();
    for (of, name, on) in [("team_a", "shop", "srv_1"), ("team_b", "blog", "srv_2")] {
        world.calls(of, on, NOON);
        world.project(of, name, true, |_| {});
    }
    let a = team("team_a");
    world.servers.fail_list(&a, true);
    assert!(matches!(world.at(NOON, "team_a"), Err(TeamActiveError::Servers(_))));
    assert!(matches!(world.at(NOON, "team_b"), Err(TeamActiveError::Servers(_))));
    world.servers.fail_list(&a, false);
    world.billing.fail(&a, true);
    assert!(matches!(world.at(NOON, "team_a"), Err(TeamActiveError::Billing(_))));
    world.billing.fail(&a, false);
    world.projects.fail(true);
    assert!(matches!(world.at(NOON, "team_a"), Err(TeamActiveError::Projects(_))));
    world.projects.fail(false);
    assert_eq!(world.at(NOON + 1, "team_a"), has(1, 1, false));
    assert_eq!(world.at(NOON + 1, "team_b"), has(1, 1, false));
}
