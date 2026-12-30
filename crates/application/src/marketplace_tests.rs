use std::collections::BTreeMap;

use weft_adapter_fakes::{
    FakeBuckets, ManualClock, MemoryActivity, MemoryEnv, MemoryMarketplace, MemoryProjects, MemoryServers,
    MemoryStorage, SequentialIds, TestSealer, TestTokens,
};
use weft_domain::marketplace::{
    MarketplaceName, MarketplaceService, ServiceStatus, TemplateId, catalog_entry,
};
use weft_domain::{AgentReport, EnvTarget, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{Clock, Ids, MarketplaceStore, Sealer, ServerStore};
use weft_testkit::block_on;

use crate::projects::{NewProject, Projects};

use super::{
    BackupBucket, ConfigureBackup, GivenBucket, HowToDelete, Marketplace, MarketplaceError, TeamMarketplace,
    password_context,
};

#[path = "marketplace_backups_tests.rs"]
mod backups;
#[path = "marketplace_deleting_tests.rs"]
mod deleting;
#[path = "marketplace_last_backup_tests.rs"]
mod last_backup;
#[path = "marketplace_own_bucket_tests.rs"]
mod own_bucket;
#[path = "marketplace_placing_tests.rs"]
mod placing;
#[path = "marketplace_schedule_tests.rs"]
mod schedule;
#[path = "marketplace_wiring_tests.rs"]
mod wiring;

pub(super) fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

/// Without a last backup, for tests of what a delete takes away.
pub(super) const AT_ONCE: HowToDelete =
    HowToDelete { without_backup: true, no_redeploy: false, dry_run: false };
pub(super) const WOULD: HowToDelete = HowToDelete { dry_run: true, ..AT_ONCE };

pub(super) struct World {
    services: MemoryMarketplace,
    activity: MemoryActivity,
    projects: MemoryProjects,
    env: MemoryEnv,
    servers: MemoryServers,
    storage: MemoryStorage,
    sealer: TestSealer,
    clock: ManualClock,
    ids: SequentialIds,
    tokens: TestTokens,
    buckets: FakeBuckets,
}

impl World {
    pub(super) fn new() -> Self {
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        let activity = MemoryActivity::default();
        let servers = MemoryServers::beside(&activity);
        let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
        let srv_1 = ServerId::parse("srv_1").unwrap();
        block_on(servers.called(&srv_1, &team(), &report, Timestamp::from_millis(1))).unwrap();
        Self {
            services: MemoryMarketplace::beside(&projects, &env, &activity, &servers),
            activity,
            projects,
            env,
            servers,
            storage: MemoryStorage::default(),
            sealer: TestSealer::default(),
            clock: ManualClock::at(1_000),
            ids: SequentialIds::default(),
            tokens: TestTokens::default(),
            buckets: FakeBuckets::default(),
        }
    }

    /// The agent of `srv_1` calls now.
    pub(super) fn srv_1_calls(&self) {
        let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
        let srv_1 = ServerId::parse("srv_1").unwrap();
        block_on(self.servers.called(&srv_1, &team(), &report, self.clock.now())).unwrap();
    }

    pub(super) fn marketplace(
        &self,
    ) -> TeamMarketplace<'_, MemoryMarketplace, MemoryProjects, MemoryEnv, MemoryServers, MemoryStorage> {
        Marketplace {
            services: &self.services,
            projects: &self.projects,
            env: &self.env,
            servers: &self.servers,
            storage: &self.storage,
            sealer: &self.sealer,
            clock: &self.clock,
            ids: &self.ids,
            tokens: &self.tokens,
        }
    }

    fn projects_api(&self) -> Projects<'_, MemoryProjects, SequentialIds, ManualClock> {
        Projects { store: &self.projects, ids: &self.ids, clock: &self.clock }
    }

    fn seed_shop(&self) {
        block_on(self.projects_api().create(
            &team(),
            &NewProject {
                name: "shop".into(),
                repo: "acme/shop".into(),
                root_directory: None,
                production_branch: None,
                dockerfile_path: None,
                node_version: None,
            },
        ))
        .unwrap();
    }

    /// Insert a neon-shaped service even while the catalog has neon Coming Soon.
    pub(super) fn seed_neon_service(&self, name: &str) -> MarketplaceService {
        let id = ServiceId::parse(&self.ids.next("svc")).unwrap();
        let password = self.ids.next("pw").replace('_', "");
        let sealed_password = self.sealer.seal(&password, &password_context(&id));
        let service = MarketplaceService {
            id,
            team: team(),
            name: MarketplaceName::parse(name).unwrap(),
            template: TemplateId::parse("neon").unwrap(),
            status: ServiceStatus::Running,
            server: Some(ServerId::parse("srv_1").unwrap()),
            image: None,
            memory_mb: None,
            port: Some(5432),
            work: None,
            sealed_password,
            links: Default::default(),
            created_at: self.clock.now(),
            detail: None,
        };
        block_on(self.services.create(service.clone())).unwrap();
        service
    }
}

#[test]
fn catalog_lists_neon_as_coming_soon() {
    let world = World::new();
    let neon = world.marketplace().catalog().into_iter().find(|c| c.id == "neon").expect("neon");
    assert_eq!(neon.status, "coming_soon");
    assert!(neon.recommended);
    assert!(world.marketplace().catalog().iter().any(|c| c.id == "svix" && c.recommended));
}

#[test]
fn refuses_coming_soon_templates_including_neon() {
    let world = World::new();
    let m = world.marketplace();
    for template in ["neon", "svix"] {
        let err = block_on(m.provision(&team(), template, "hooks", BTreeMap::new(), None)).unwrap_err();
        assert!(err.to_string().contains("coming soon"), "{template}: {err}");
    }
}

/// An id is unique, and made from the clock where the system has no randomness to give; this opens a database to its superuser.
#[test]
fn a_services_password_is_a_token_and_no_id() {
    let world = World::new();
    let neon = catalog_entry(&TemplateId::parse("neon").unwrap()).unwrap();
    let name = MarketplaceName::parse("shop-db").unwrap();
    let begun = world.marketplace().begun(&team(), neon, name).unwrap();
    let password = world.sealer.open(&begun.sealed_password, &password_context(&begun.id)).unwrap();
    assert_eq!(password, "wbt_test_token_000000", "the first of the platform's tokens");
}

/// A bucket nobody had tried, and a schedule that was none, were kept and never told of.
#[test]
fn keeps_no_bucket_that_does_not_open_and_no_schedule_that_is_none() {
    let world = World::new();
    world.seed_neon_service("shop-db");
    let m = world.marketplace();
    let set = |secret: &str, schedule: &str| {
        let given = GivenBucket {
            endpoint: "https://s3.example.com".into(),
            region: "auto".into(),
            bucket: "backups".into(),
            prefix: None,
            access_key: "AKIAEXAMPLE".into(),
            secret: secret.into(),
        };
        let input = ConfigureBackup { bucket: BackupBucket::Given(given), schedule: Some(schedule.into()) };
        block_on(m.configure_backup(&world.buckets, &team(), "shop-db", input))
    };
    let store = world.buckets.make("backups", "AKIAEXAMPLE", "secret-key-value");
    let refused = set("another-secret-value", "").unwrap_err();
    assert!(matches!(refused, MarketplaceError::Check(_)), "{refused}");
    let refused = set("secret-key-value", "whenever").unwrap_err().to_string();
    assert!(refused.contains("`whenever` is not a cron schedule"), "{refused}");
    assert_eq!(block_on(m.show(&team(), "shop-db")).unwrap().backups_to, None);

    store.deny(weft_ports::StoreOperation::Delete);
    let refused = set("secret-key-value", "").unwrap_err().to_string();
    assert!(refused.contains("cannot delete objects"), "{refused}");
    store.allow(weft_ports::StoreOperation::Delete);
    assert!(set("secret-key-value", " 0 4 * * * ").unwrap().backups_to.is_some());
    assert!(set("secret-key-value", " ").unwrap().backups_to.is_some(), "left empty, on demand alone");
}

#[test]
fn unlink_preview_leaves_production_database_url() {
    let world = World::new();
    world.seed_shop();
    world.seed_neon_service("shop-db");
    let m = world.marketplace();
    block_on(m.link(&team(), "shop-db", "shop", Some("production,preview"), false)).unwrap();

    let project = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    let production_before =
        block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().remove("DATABASE_URL").unwrap();
    assert!(block_on(vars.values(&project.id, EnvTarget::Preview)).unwrap().contains_key("DATABASE_URL"));

    block_on(m.unlink(&team(), "shop-db", "shop", Some("preview"), false)).unwrap();

    let production_after =
        block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().remove("DATABASE_URL").unwrap();
    assert_eq!(production_before, production_after);
    assert!(!block_on(vars.values(&project.id, EnvTarget::Preview)).unwrap().contains_key("DATABASE_URL"));
}

#[test]
fn unlink_without_a_matching_link_does_not_clear_env() {
    let world = World::new();
    world.seed_shop();
    world.seed_neon_service("shop-db");
    let m = world.marketplace();
    block_on(m.link(&team(), "shop-db", "shop", Some("production"), false)).unwrap();
    let project = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    let before =
        block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().remove("DATABASE_URL").unwrap();

    block_on(m.unlink(&team(), "shop-db", "shop", Some("preview"), false)).unwrap();

    let after =
        block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().remove("DATABASE_URL").unwrap();
    assert_eq!(before, after);
}

#[test]
fn delete_unsets_linked_env_vars() {
    let world = World::new();
    world.seed_shop();
    world.seed_neon_service("shop-db");
    let m = world.marketplace();
    block_on(m.link(&team(), "shop-db", "shop", Some("production"), false)).unwrap();
    let project = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    assert!(block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().contains_key("DATABASE_URL"));

    assert!(block_on(m.delete(&team(), "shop-db", AT_ONCE)).unwrap().is_some());

    assert!(!block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().contains_key("DATABASE_URL"));
}

#[test]
fn links_database_url() {
    let world = World::new();
    world.seed_shop();
    world.seed_neon_service("shop-db");
    let m = world.marketplace();
    let linked = block_on(m.link(&team(), "shop-db", "shop", Some("production"), false)).unwrap();
    assert_eq!(linked.service.projects.iter().map(|p| p.to_string()).collect::<Vec<_>>(), ["shop"]);

    let project = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    let values = block_on(vars.values(&project.id, EnvTarget::Production)).unwrap();
    assert!(values.get("DATABASE_URL").unwrap().starts_with("postgres://weft:"));
}
