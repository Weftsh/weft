use std::sync::Mutex;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryActivity, MemoryDeployments, MemoryProjects, MemoryUptime};
use weft_domain::{
    ACME_TLS_GRACE, ALERT_LEASE, AccessPolicy, EmailAddress, Found, FreezePolicy, ProductionAlias, Project,
    ProjectId, ProjectSlug, RepoRef, Revision, RevisionId, RevisionStatus, TeamId, Timestamp, UptimeStatus,
};
use weft_ports::AlertStore;
use weft_testkit::block_on;

use super::*;

/// 14:00:05 on some day, as milliseconds since the epoch.
const START: u64 = 29_414_280 * 60_000 + 5_000;

/// Answers each check with the next of what it was given, and remembers where it was sent.
#[derive(Default)]
struct Scripted {
    answers: Mutex<Vec<Found>>,
    asked: Mutex<Vec<String>>,
}

impl Scripted {
    fn will(&self, found: Found) {
        self.answers.lock().unwrap().insert(0, found);
    }
}

impl UptimeProbe for Scripted {
    async fn check(&self, url: &str) -> Found {
        self.asked.lock().unwrap().push(url.to_owned());
        self.answers.lock().unwrap().pop().expect("an answer scripted for every check")
    }
}

fn status(code: u16) -> Found {
    Found::Answered { status: code, took_ms: 12 }
}

struct World {
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    store: MemoryUptime,
    clock: ManualClock,
    activity: MemoryActivity,
    probe: Scripted,
}

impl World {
    fn new() -> Self {
        Self {
            projects: MemoryProjects::default(),
            deployments: MemoryDeployments::default(),
            store: MemoryUptime::default(),
            clock: ManualClock::at(START),
            activity: MemoryActivity::default(),
            probe: Scripted::default(),
        }
    }

    fn uptime(&self) -> Uptime<'_, MemoryProjects, MemoryDeployments, MemoryUptime, ManualClock> {
        Uptime {
            projects: &self.projects,
            deployments: &self.deployments,
            store: &self.store,
            clock: &self.clock,
            platform_domain: "weft.sh",
            canonical: &super::PLATFORM_ONLY,
        }
    }

    /// A project of team `team`, with a build in production if `live`.
    fn project(&self, id: &str, name: &str, live: bool) -> Project {
        let project = Project {
            id: ProjectId::parse(id).unwrap(),
            team: TeamId::parse("team_acme").unwrap(),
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
        block_on(self.projects.create(project.clone())).unwrap();
        if live {
            let revision = RevisionId::parse(&format!("rev_{name}")).unwrap();
            block_on(self.deployments.add_revision(Revision {
                id: revision.clone(),
                project: project.id.clone(),
                branch: "main".to_owned(),
                environment: weft_domain::EnvTarget::Production,
                commit: None,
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
            block_on(self.deployments.save_alias(&project.id, &alias, 0)).unwrap();
        }
        project
    }

    /// One minute later, a check of `project` that finds `found`.
    fn check(&self, project: &Project, found: Found) -> Option<Checked> {
        self.clock.advance(Duration::from_secs(60));
        self.probe.will(found);
        block_on(self.uptime().check(project, &self.probe, &self.activity)).unwrap()
    }

    fn log(&self) -> Vec<String> {
        let team = TeamId::parse("team_acme").unwrap();
        let entries = block_on(self.activity.recent(&team, 20)).unwrap();
        entries.into_iter().rev().map(|e| format!("{}: {} ({})", e.by, e.what, e.why)).collect()
    }
}

#[test]
fn checks_only_projects_with_something_in_production() {
    let world = World::new();
    world.project("prj_shop", "shop", true);
    world.project("prj_blog", "blog", false);
    let due: Vec<String> =
        block_on(world.uptime().due()).unwrap().iter().map(|p| p.name.to_string()).collect();
    assert_eq!(due, ["shop"]);
}

#[test]
fn skips_worker_only_projects_even_with_production() {
    let world = World::new();
    let jobs = world.project("prj_jobs", "jobs", true);
    assert!(block_on(world.projects.set_worker_only(&jobs.id, true)).unwrap());
    world.project("prj_shop", "shop", true);
    let due: Vec<String> =
        block_on(world.uptime().due()).unwrap().iter().map(|p| p.name.to_string()).collect();
    assert_eq!(due, ["shop"], "worker-only jobs has production but no HTTP to probe");
}

#[test]
fn checks_production_where_a_visitor_reaches_it() {
    let world = World::new();
    let shop = world.project("prj_shop", "shop", true);
    let checked = world.check(&shop, status(200)).unwrap();
    let shop_url = format!("https://shop-{}.weft.sh/", weft_domain::project_scope(&shop.id));
    assert_eq!(world.probe.asked.lock().unwrap().as_slice(), [shop_url.as_str()]);
    assert_eq!(checked.check.found, status(200));
    assert_eq!(checked.check.minute, check_minute(world.clock.now()));
    assert_eq!(checked.change, None);
}

/// A project whose verified custom domain is `domain`, if any.
struct Verified(Option<&'static str>);

impl CanonicalProduction for Verified {
    async fn verified_domain(&self, _project: &Project) -> Result<Option<String>, UptimeError> {
        Ok(self.0.map(str::to_owned))
    }
}

#[test]
fn checks_production_at_its_verified_custom_domain_when_it_has_one() {
    let world = World::new();
    let shop = world.project("prj_shop", "shop", true);
    let blog = world.project("prj_blog", "blog", true);
    let custom = Verified(Some("shop.example.com"));
    let none = Verified(None);
    let uptime = |canonical| Uptime {
        projects: &world.projects,
        deployments: &world.deployments,
        store: &world.store,
        clock: &world.clock,
        platform_domain: "weft.sh",
        canonical,
    };
    assert_eq!(block_on(uptime(&custom).url(&shop)).unwrap(), "https://shop.example.com/");
    assert_eq!(
        block_on(uptime(&none).url(&blog)).unwrap(),
        format!("https://blog-{}.weft.sh/", weft_domain::project_scope(&blog.id))
    );
    world.probe.will(status(200));
    block_on(uptime(&custom).check(&shop, &world.probe, &world.activity)).unwrap();
    assert_eq!(world.probe.asked.lock().unwrap().as_slice(), ["https://shop.example.com/"]);
    let report = block_on(uptime(&custom).read(&shop, true)).unwrap();
    assert_eq!(report.url.as_deref(), Some("https://shop.example.com/"));
}

/// However many control planes check in the same minute, one of them does (`Uptime.tla`'s `OneCheckAMinute`).
#[test]
fn checks_a_production_once_a_minute() {
    let world = World::new();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200)).unwrap();
    let again = block_on(world.uptime().check(&shop, &world.probe, &world.activity)).unwrap();
    assert_eq!(again, None);
    assert_eq!(world.probe.asked.lock().unwrap().len(), 1, "the second was never made");
}

#[test]
fn tells_the_team_once_when_production_goes_down_and_once_when_it_comes_back() {
    let world = World::new();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.check(&shop, status(502));
    assert!(world.log().is_empty(), "one failed check is not an outage");
    world.check(&shop, Found::Failed { why: "no answer within 10 seconds".into(), took_ms: 10_000 });
    world.check(&shop, status(502));
    world.check(&shop, status(200));
    assert_eq!(
        world.log(),
        [
            format!(
                "weft: shop's production is down [{}]: no answer within 10 seconds from https://shop-{}.weft.sh/ \
             (2 checks in a row got no answer or a server error)",
                shop.id,
                weft_domain::project_scope(&shop.id)
            ),
            format!(
                "weft: shop's production is back up [{}] after 3 minutes (https://shop-{}.weft.sh/ answered 200 in 12 ms)",
                shop.id,
                weft_domain::project_scope(&shop.id)
            ),
        ]
    );
}

#[test]
fn reads_the_last_days_checks_and_how_many_production_answered() {
    let world = World::new();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.clock.advance(Duration::from_secs(24 * 3600));
    world.check(&shop, status(503));
    world.check(&shop, status(200));
    let report = block_on(world.uptime().read(&shop, true)).unwrap();
    let shop_url = format!("https://shop-{}.weft.sh/", weft_domain::project_scope(&shop.id));
    assert_eq!(report.url.as_deref(), Some(shop_url.as_str()));
    assert_eq!(report.answered, (1, 2), "the check a day ago is left out");
    assert_eq!(report.record.standing.map(|s| s.status), Some(UptimeStatus::Up));
}

#[test]
fn reads_no_address_for_a_project_with_no_production() {
    let world = World::new();
    let blog = world.project("prj_blog", "blog", false);
    let report = block_on(world.uptime().read(&blog, false)).unwrap();
    assert_eq!(report.url, None);
    assert_eq!(report.answered, (0, 0));
}

fn tls_fail() -> Found {
    Found::Failed {
        why: "HTTPS at 203.0.113.1 has no certificate for shop.weft.test yet".into(),
        took_ms: 40,
    }
}

fn confirm_alerts(world: &World) {
    let team = TeamId::parse("team_acme").unwrap();
    let address = EmailAddress::parse("ops@example.com").unwrap();
    let now = world.clock.now();
    block_on(world.activity.add_address(&team, &address, "digest", now, now.plus(Duration::from_secs(3600))))
        .unwrap();
    assert!(block_on(world.activity.confirm("digest", now)).unwrap().is_some());
}

fn due_whats(world: &World) -> Vec<String> {
    block_on(world.activity.claim_alerts(world.clock.now(), ALERT_LEASE, 10))
        .unwrap()
        .into_iter()
        .map(|a| a.entry.what)
        .collect()
}

#[test]
fn first_deploy_tls_failure_within_acme_grace_is_logged_but_not_mailed_yet() {
    let world = World::new();
    confirm_alerts(&world);
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, tls_fail());
    world.check(&shop, tls_fail());
    assert!(
        world.log().iter().any(|line| line.contains("production is down") && line.contains("certificate")),
        "probe state and activity still record the outage: {:?}",
        world.log()
    );
    let due = due_whats(&world);
    assert!(due.is_empty(), "mail waits for the ACME grace: {due:?}");
}

#[test]
fn first_deploy_tls_failure_past_acme_grace_is_still_unmailed_without_a_healthy_baseline() {
    let world = World::new();
    confirm_alerts(&world);
    let shop = world.project("prj_shop", "shop", true);
    let first = world.check(&shop, tls_fail()).unwrap().check.at;
    world.check(&shop, tls_fail());
    world.clock.advance(ACME_TLS_GRACE);
    let whats = due_whats(&world);
    assert!(whats.is_empty(), "decision 0197: no uptime mail until production has answered once: {whats:?}");
    assert!(world.clock.now().since(first) >= ACME_TLS_GRACE);
}

#[test]
fn first_deploy_tls_recovery_inside_grace_withdraws_the_deferred_mail() {
    let world = World::new();
    confirm_alerts(&world);
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, tls_fail());
    world.check(&shop, tls_fail());
    world.check(&shop, status(200));
    assert!(
        world.log().iter().any(|line| line.contains("back up")),
        "recovery is in the activity log: {:?}",
        world.log()
    );
    world.clock.advance(ACME_TLS_GRACE);
    assert!(due_whats(&world).is_empty(), "deferred down mail was withdrawn on recovery");
}

#[path = "uptime_noise_tests.rs"]
mod noise;
