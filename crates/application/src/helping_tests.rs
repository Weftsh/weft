use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{
    AgentReport, Arch, BuildEnd, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, Project,
    ProjectSlug, RepoRef, Revision, RevisionId, RevisionStatus, ServerLabel, TeamId, Timestamp,
};
use weft_testkit::block_on;

use super::*;
use crate::Claim;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;
use crate::placing::ids_of;

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 99 };
const EVERY: &str = "prod,preview,build";
const X86: Option<Arch> = Some(Arch::X86_64);

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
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
    }
}

/// A team with a bucket whose `srv_1` runs `shop` and `blog`, and is building `blog`; `srv_2` and `srv_3` have nothing.
struct World {
    /// What `srv_1`, `srv_2` and `srv_3` are labelled.
    labels: [&'static str; 3],
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
    bucket: bool,
    /// `srv_1`'s build of `blog`.
    blog: Option<Job>,
}

impl World {
    /// Every server carries `labels`' own, `srv_1` first, and has the same kind of processor.
    fn labelled(labels: [&'static str; 3]) -> Self {
        let mut world = Self {
            labels,
            jobs: MemoryJobs::default(),
            deployments: MemoryDeployments::default(),
            servers: MemoryServers::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(0),
            bucket: true,
            blog: None,
        };
        world.says("srv_1", labels[0], X86);
        for name in ["shop", "blog"] {
            let app = Placement {
                project: project(name).id,
                environment: EnvTarget::Production,
                server: server("srv_1"),
                memory_mb: 512,
                placed_at: world.clock.now(),
            };
            block_on(world.servers.place(app)).unwrap();
        }
        world.deploy("blog");
        world.blog = world.asks("srv_1").job;
        assert!(world.blog.is_some());
        world.call_in();
        world
    }

    /// Nothing is labelled by hand.
    fn new() -> Self {
        Self::labelled([EVERY; 3])
    }

    /// Every server calls in as it did at first.
    fn call_in(&self) {
        for (id, labels) in ["srv_1", "srv_2", "srv_3"].into_iter().zip(self.labels) {
            self.says(id, labels, X86);
        }
    }

    fn says(&self, id: &str, labels: &str, arch: Option<Arch>) {
        self.says_as(&TeamId::first(), id, labels, arch);
    }

    fn says_as(&self, team: &TeamId, id: &str, labels: &str, arch: Option<Arch>) {
        let report = AgentReport { arch, builds_ahead: true, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&server(id), team, &report, self.clock.now())).unwrap();
        let labels = ServerLabel::parse_set(labels).unwrap();
        block_on(self.servers.label(team, &server(id), labels)).unwrap();
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: POLICY,
            gate: Unbilled,
        }
    }

    fn deploy(&self, name: &str) -> RevisionId {
        self.clock.advance(Duration::from_millis(1));
        block_on(self.builds().deploy(&project(name), "main", None)).unwrap().0.id
    }

    fn ours() -> [Project; 3] {
        ["shop", "blog", "new"].map(project)
    }

    fn asks(&self, id: &str) -> Claim {
        block_on(self.builds().claim_for(&server(id), &TeamId::first(), self.bucket, &Self::ours(), true))
            .unwrap()
    }

    /// The revision `id` is given to build ahead, if it is given anything.
    fn given_ahead(&self, id: &str) -> Option<RevisionId> {
        let job = self.asks(id).job?;
        assert!(job.kind.is_ahead(), "{job:?}");
        Some(job.kind.revision().clone())
    }

    /// The deploy `id` is given as its own, if it is given anything, and whether it was built ahead.
    fn given_its_own(&self, id: &str) -> Option<(RevisionId, bool)> {
        let claim = self.asks(id);
        let job = claim.job?;
        assert!(job.kind.is_deploy(), "{job:?}");
        Some((job.kind.revision().clone(), claim.built_ahead))
    }

    fn reports(&self, job: &Job, id: &str, end: BuildEnd) -> RevisionStatus {
        block_on(self.builds().report(&job.id, &server(id), end, Vec::new(), None, None)).unwrap().status
    }

    /// `srv_1` is done with `blog`.
    fn comes_back(&self) {
        self.reports(self.blog.as_ref().unwrap(), "srv_1", BuildEnd::Ready);
    }

    /// The report of `deploy`'s build was only slow: it lands after the build was queued again.
    fn is_kept_ready(&self, deploy: &RevisionId) {
        let (builds, shop) = (self.builds(), project("shop").id);
        let deployments = builds.deployments();
        let kept = block_on(deployments.finish(&shop, deploy, BuildEnd::Ready, Vec::new(), None, None));
        assert_eq!(kept.unwrap().status, RevisionStatus::Ready);
    }

    /// The jobs of `shop` that wait.
    fn waiting(&self) -> Vec<Job> {
        block_on(self.jobs.waiting(&[project("shop").id], self.clock.now())).unwrap()
    }

    /// The jobs under a live lease, each with who holds it.
    fn held(&self) -> Vec<(Job, ServerId)> {
        let leased = block_on(self.jobs.leased(&ids_of(&Self::ours()), self.clock.now())).unwrap();
        leased
            .into_iter()
            .map(|job| (job.clone(), job.lease.holder(self.clock.now()).unwrap().clone()))
            .collect()
    }

    fn held_by(&self, id: &str) -> Option<Job> {
        self.held().into_iter().find(|(_, holder)| holder == &server(id)).map(|(job, _)| job)
    }

    /// `quiet` stops calling until its lease is over; the others go on, and renew what they hold.
    fn goes_quiet(&self, quiet: &str) {
        for seconds in [20, 11] {
            self.clock.advance(Duration::from_secs(seconds));
            for (job, holder) in self.held() {
                if holder != server(quiet) {
                    block_on(self.builds().renew(&job.id, &holder)).unwrap();
                }
            }
        }
    }

    /// A drain's move of `shop` from `srv_1` to `srv_3` is booked.
    fn moves_shop(&self) {
        let now = self.clock.now();
        let moving = Move {
            id: MoveId::parse("mov_1").unwrap(),
            team: TeamId::first(),
            project: project("shop").id,
            environment: EnvTarget::Production,
            from: server("srv_1"),
            to: server("srv_3"),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(block_on(self.servers.book(moving)).unwrap());
    }

    fn revision(&self, id: &RevisionId) -> Revision {
        let shop = block_on(self.deployments.revision(&project("shop").id, id)).unwrap();
        shop.unwrap()
    }
}

#[test]
fn an_idle_server_builds_for_the_one_at_work_which_takes_the_build_and_keeps_the_app() {
    let world = World::new();
    let shop = world.deploy("shop");
    let ahead = world.asks("srv_2").job.expect("srv_1 is at work, and srv_2 is not");
    assert!(ahead.kind.is_ahead() && ahead.kind.revision() == &shop);
    assert_eq!(world.asks("srv_3").job, None, "it is built once");
    assert_eq!(world.reports(&ahead, "srv_2", BuildEnd::Ready), RevisionStatus::Building, "not ready yet");
    world.comes_back();
    assert_eq!(world.given_its_own("srv_1"), Some((shop, true)), "and its release command is not run again");
    let placements = block_on(world.servers.placements()).unwrap();
    assert!(placements.iter().all(|placed| placed.server == server("srv_1")), "{placements:?}");
}

#[test]
fn a_deploy_waits_for_its_own_server_when_a_point_of_the_rule_does_not_hold() {
    let idle = World::new();
    idle.comes_back();
    idle.deploy("shop");
    assert_eq!(idle.asks("srv_2").job, None, "srv_1 is not at work");
    let no_bucket = World { bucket: false, ..World::new() };
    no_bucket.deploy("shop");
    assert_eq!(no_bucket.asks("srv_2").job, None, "there is nothing to hand it over in");
    let no_label = World::labelled([EVERY, "prod", "prod,preview"]);
    no_label.deploy("shop");
    assert_eq!(no_label.asks("srv_2").job, None, "it builds for nobody");
    for (apps, builds) in [(X86, Some(Arch::Aarch64)), (X86, None), (None, X86), (None, None)] {
        let world = World::new();
        world.says("srv_1", EVERY, apps);
        world.says("srv_2", EVERY, builds);
        world.deploy("shop");
        assert_eq!(world.asks("srv_2").job, None, "{builds:?} for {apps:?}");
        world.comes_back();
        assert!(world.given_its_own("srv_1").is_some_and(|(_, ahead)| !ahead));
    }
}

#[test]
fn a_server_builds_for_another_only_when_there_is_nothing_else_for_it() {
    let world = World::new();
    let shop = world.deploy("shop");
    // Newer than shop's, and placed on srv_2 by the claim that hands it out.
    let own = world.deploy("new");
    assert_eq!(world.given_its_own("srv_2"), Some((own, false)), "its own first");
    assert_eq!(world.given_ahead("srv_3"), Some(shop));
}

#[test]
fn the_apps_server_builds_what_its_builder_went_quiet_on_also_on_the_last_attempt() {
    for attempts in 1..=POLICY.max_attempts {
        let world = World::new();
        let shop = world.deploy("shop");
        for _ in 0..attempts {
            world.call_in();
            assert_eq!(world.given_ahead("srv_2"), Some(shop.clone()));
            world.goes_quiet("srv_2");
        }
        // Any server's look ends a build that ran out of attempts.
        let looked = block_on(world.builds().expire()).unwrap();
        assert!(looked.0.is_empty(), "no deployment ended: {looked:?}");
        assert_eq!(world.revision(&shop).status, RevisionStatus::Building);
        world.comes_back();
        assert_eq!(world.given_its_own("srv_1"), Some((shop, false)), "after {attempts} attempts");
    }
}

/// A prebuild that was queued and never taken is closed once its deploy's own job is. That is no failed build: the job
/// is tried again after its server went quiet.
#[test]
fn a_deploy_tried_again_does_not_fail_for_a_prebuild_nobody_needed() {
    for labels in [EVERY, "prod,preview"] {
        let world = World::labelled([labels, "build", "build"]);
        world.comes_back();
        let shop = world.deploy("shop");
        let deploy =
            block_on(world.jobs.waiting(&ids_of(&World::ours()), world.clock.now())).unwrap().remove(0);
        block_on(world.builds().queue_ahead(&deploy)).unwrap();
        world.clock.advance(Duration::from_secs(61));
        world.says("srv_1", labels, X86);
        assert_eq!(world.given_its_own("srv_1"), Some((shop.clone(), false)), "no build server is online");
        world.says("srv_2", "build", X86);
        assert_eq!(world.asks("srv_2").job, None, "and the prebuild is closed");
        world.goes_quiet("srv_1");
        world.says("srv_1", labels, X86);
        assert_eq!(world.given_its_own("srv_1"), Some((shop, false)), "labelled {labels}");
    }
}

#[test]
fn a_build_that_fails_on_the_idle_server_fails_the_deploy_with_its_name_and_is_not_built_again() {
    let world = World::new();
    let shop = world.deploy("shop");
    let ahead = world.asks("srv_2").job.unwrap();
    let failed = BuildEnd::Failed("npm run build exited with 1".to_owned());
    assert_eq!(world.reports(&ahead, "srv_2", failed), RevisionStatus::Failed);
    let why = world.revision(&shop).failure;
    assert_eq!(why.as_deref(), Some("built on srv_2: npm run build exited with 1"));
    world.comes_back();
    assert_eq!(world.asks("srv_1").job, None);
    assert_eq!(world.asks("srv_2").job, None);
}

#[test]
fn an_app_with_no_server_and_one_moving_with_nothing_routed_are_not_built_ahead() {
    let world = World::labelled([EVERY, "build", EVERY]);
    world.deploy("new");
    assert_eq!(world.asks("srv_2").job, None, "nobody knows yet what will run it");
    let world = World::new();
    world.moves_shop();
    let shop = world.deploy("shop");
    assert_eq!(world.asks("srv_2").job, None, "it is srv_3's");
    assert_eq!(world.given_its_own("srv_3"), Some((shop, false)));
}

#[test]
fn another_teams_server_is_never_given_it() {
    let world = World::new();
    let other = TeamId::parse("team_other").unwrap();
    world.says_as(&other, "srv_theirs", EVERY, X86);
    world.deploy("shop");
    let theirs = [project("theirs")];
    let claim = block_on(world.builds().claim_for(&server("srv_theirs"), &other, true, &theirs, true));
    assert_eq!(claim.unwrap(), Claim::default());
    // Nor if its projects were ever read as this team's: the app's server is none of its own.
    let claim = block_on(world.builds().claim_for(&server("srv_theirs"), &other, true, &World::ours(), true));
    assert_eq!(claim.unwrap().job, None);
}

/// A build server labelled by hand no longer waits until the app's server asks.
#[test]
fn a_build_server_is_given_the_build_while_the_apps_server_is_at_work() {
    let world = World::labelled(["prod,preview", "build", "build"]);
    let shop = world.deploy("shop");
    assert_eq!(world.given_ahead("srv_2"), Some(shop));
}

#[test]
fn says_that_a_deploy_waits_which_another_server_may_build_now() {
    let world = World::new();
    world.comes_back();
    world.deploy("shop");
    world.deploy("blog");
    assert!(world.asks("srv_1").deploy_waits, "blog waits, and srv_1 is at work on shop");
    let world = World { bucket: false, ..World::new() };
    world.comes_back();
    world.deploy("shop");
    world.deploy("blog");
    assert!(!world.asks("srv_1").deploy_waits, "nobody may build it");
    let world = World::new();
    world.comes_back();
    world.deploy("shop");
    world.deploy("shop");
    assert!(!world.asks("srv_1").deploy_waits, "the second waits for the first");
}

#[path = "helping_order_tests.rs"]
mod order;
#[path = "helping_unread_tests.rs"]
mod unread;
#[path = "helping_walk_tests.rs"]
mod walk;
