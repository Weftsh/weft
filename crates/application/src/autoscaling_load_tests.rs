//! The autoscaler reading the team's minutes (decision 0093): a busy server's app moves to a quiet one.

use weft_domain::MoveCause;
use weft_domain::{
    MinuteTotals, MovePhase, ProductionAlias, ProjectSlug, RepoRef, Revision, RevisionId, RevisionStatus,
};
use weft_ports::{DeploymentStore, MINUTE_MS, MetricRow, MetricStore, MoveStore};

use super::*;

impl World {
    /// The team's project `shop`, `blog`, ... with id `prj_<name>`, its production placed on `server`.
    fn running(&self, name: &str, server: &str) -> ProjectId {
        let project = ProjectId::parse(&format!("prj_{name}")).unwrap();
        let created = Project {
            id: project.clone(),
            team: self.team.clone(),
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
            created_at: self.clock.now(),
        };
        block_on(self.projects.create(created)).unwrap();
        let placement = Placement {
            project: project.clone(),
            environment: EnvTarget::Production,
            server: id(server),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
        project
    }

    /// `project`'s production is rev_1, a preview that was promoted; its previews are placed on `server`.
    fn promoted(&self, project: &ProjectId, server: &str) {
        let revision = RevisionId::parse("rev_1").unwrap();
        block_on(self.deployments.add_revision(Revision {
            id: revision.clone(),
            project: project.clone(),
            branch: "feature".to_owned(),
            environment: EnvTarget::Preview,
            commit: Some("abc123".to_owned()),
            commit_message: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            promoted_from: None,
            stops: 0,
            removed: None,
            created_at: self.clock.now(),
        }))
        .unwrap();
        let mut alias = ProductionAlias::default();
        alias.promote(&revision, RevisionStatus::Ready, 0).unwrap();
        block_on(self.deployments.save_alias(project, &alias, 0)).unwrap();
        let previews = Placement {
            project: project.clone(),
            environment: EnvTarget::Preview,
            server: id(server),
            memory_mb: 256,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(previews)).unwrap();
    }

    /// The team's server `server`, calling in with 4096 MB and `cpus` processors.
    fn calls_in(&self, server: &str, cpus: u32) {
        let report = AgentReport { cpus: Some(cpus), ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&id(server), &self.team, &report, self.clock.now())).unwrap();
    }

    /// `project`'s minutes on `server` over the last quarter hour: `percent` of 2 processors each minute, and asked
    /// 600 times a minute within 20 ms.
    pub(super) fn used(&self, project: &ProjectId, server: &str, percent: u64) {
        let now = self.clock.now().as_millis();
        let last = now - now % MINUTE_MS - MINUTE_MS;
        let rows = (0..15)
            .map(|back| MetricRow {
                revision: "rev_1".to_owned(),
                server: server.to_owned(),
                minute: last - back * MINUTE_MS,
                totals: MinuteTotals {
                    requests: 600,
                    p95_us: 20_000,
                    cpu_ms: Some(percent * 2 * MINUTE_MS / 100),
                    ..MinuteTotals::default()
                },
            })
            .collect();
        block_on(self.metrics.record(project, rows, self.clock.now())).unwrap();
    }
}

#[test]
fn moves_the_busiest_app_off_a_server_whose_apps_use_most_of_its_processors_and_says_why() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    let docs = world.running("docs", "srv_two");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    world.used(&docs, "srv_two", 10);
    let entry = world.tick().expect("it acts");
    assert_eq!((entry.what.as_str(), entry.done), ("moving shop's production from srv_own to srv_two", true));
    assert_eq!(
        entry.why,
        "srv_own's apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%; srv_two is quiet \
         and has room for it"
    );
    let booked = block_on(world.servers.moving()).unwrap();
    assert_eq!(booked.len(), 1);
    let booked = &booked[0];
    assert_eq!(
        (booked.project.as_str(), booked.from.as_str(), booked.to.as_str()),
        ("prj_shop", "srv_own", "srv_two")
    );
    assert_eq!((booked.phase, booked.cause), (MovePhase::Booked, MoveCause::Autoscaler));
    assert_eq!(world.tick(), None, "it cools down, and the app is moving");
}

/// Production of shop is a preview that was promoted: on the server it keeps busy, it is the app that moves.
#[test]
fn moves_a_busy_production_that_serves_a_promoted_preview() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    world.promoted(&shop, "srv_two");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    let entry = world.tick().expect("it acts");
    assert_eq!((entry.what.as_str(), entry.done), ("moving shop's production from srv_own to srv_two", true));
}

#[test]
fn only_says_which_app_it_would_move_in_a_dry_run() {
    let world = World::new(4096, "2", ScalingMode::DryRun);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    let entry = world.tick().expect("it says");
    assert_eq!((entry.what.as_str(), entry.done), ("would move an app off srv_own to srv_two", false));
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

#[test]
fn moves_nothing_off_a_server_whose_processors_its_agent_did_not_say() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_two", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    assert_eq!(world.tick(), None, "memory alone decides, and half of srv_own is free");
}

#[test]
fn a_move_off_a_busy_server_cancelled_leaves_it_as_it_was() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    world.tick().expect("it moves shop");
    // srv_two stops calling in before it stages the build; srv_own goes on.
    world.clock.advance(Duration::from_secs(90));
    world.calls_in("srv_own", 2);
    assert!(block_on(world.autoscaling().moving().step(false, &world.autoscaling().builds())).unwrap());
    let entry = block_on(world.activity.recent(&world.team, 1)).unwrap().remove(0);
    assert_eq!(entry.what, "stopped moving shop's production to srv_two: it stays on srv_own");
    assert_eq!(entry.why, "srv_two stopped calling in", "srv_own never stopped taking apps");
    assert_eq!(world.standing(&id("srv_own")), Standing::Active);
}

#[path = "autoscaling_only_builds_tests.rs"]
mod only_builds;
#[path = "autoscaling_spreads_tests.rs"]
mod spreads;
