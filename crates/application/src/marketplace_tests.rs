use std::collections::BTreeMap;

use weft_adapter_fakes::{
    ManualClock, MemoryEnv, MemoryMarketplace, MemoryProjects, SequentialIds, TestSealer,
};
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, ServiceStatus, TemplateId};
use weft_domain::{EnvTarget, ServiceId, TeamId};
use weft_ports::{Clock, Ids, MarketplaceStore, Sealer};
use weft_testkit::block_on;

use crate::projects::{NewProject, Projects};

use super::{Marketplace, password_context};

#[path = "marketplace_wiring_tests.rs"]
mod wiring;

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn other_team() -> TeamId {
    TeamId::parse("team_b").unwrap()
}

struct World {
    services: MemoryMarketplace,
    projects: MemoryProjects,
    env: MemoryEnv,
    sealer: TestSealer,
    clock: ManualClock,
    ids: SequentialIds,
}

impl World {
    fn new() -> Self {
        let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
        Self {
            services: MemoryMarketplace::beside(&projects, &env),
            projects,
            env,
            sealer: TestSealer::default(),
            clock: ManualClock::at(1_000),
            ids: SequentialIds::default(),
        }
    }

    fn marketplace(
        &self,
    ) -> Marketplace<'_, MemoryMarketplace, MemoryProjects, MemoryEnv, TestSealer, ManualClock, SequentialIds>
    {
        Marketplace {
            services: &self.services,
            projects: &self.projects,
            env: &self.env,
            sealer: &self.sealer,
            clock: &self.clock,
            ids: &self.ids,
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

    /// Insert a neon-shaped service even while the catalog marks neon Coming Soon (Phase 1).
    fn seed_neon_service(&self, name: &str) -> MarketplaceService {
        let id = ServiceId::parse(&self.ids.next("svc")).unwrap();
        let password = self.ids.next("pw").replace('_', "");
        let sealed_password = self.sealer.seal(&password, &password_context(&id));
        let service = MarketplaceService {
            id,
            team: team(),
            name: MarketplaceName::parse(name).unwrap(),
            template: TemplateId::parse("neon").unwrap(),
            status: ServiceStatus::Running,
            server: Some(weft_domain::ServerId::parse("srv_1").unwrap()),
            port: Some(5432),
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

    assert!(block_on(m.delete(&team(), "shop-db", false)).unwrap().is_some());

    assert!(!block_on(vars.values(&project.id, EnvTarget::Production)).unwrap().contains_key("DATABASE_URL"));
}

#[test]
fn update_backup_refuses_cross_tenant_mutation() {
    let world = World::new();
    let seeded = world.seed_neon_service("shop-db");
    let m = world.marketplace();
    let backup = crate::ConfigureBackup {
        endpoint: "https://s3.example.com".into(),
        region: "auto".into(),
        bucket: "backups".into(),
        prefix: Some("weft".into()),
        access_key: "AKIAEXAMPLE".into(),
        secret: "secret-key-value".into(),
        schedule: None,
    };
    block_on(m.configure_backup(&team(), "shop-db", backup)).unwrap();
    let pending = block_on(m.backup(&team(), "shop-db")).unwrap();

    let patch = weft_domain::marketplace::BackupUpdate {
        status: weft_domain::marketplace::BackupStatus::Complete,
        bytes: Some(1),
        finished_at: Some(world.clock.now()),
        detail: None,
    };
    let crossed =
        block_on(world.services.update_backup(&other_team(), &seeded.id, &pending.id, patch.clone()))
            .unwrap();
    assert!(crossed.is_none(), "wrong team must not mutate another team's backup");

    let wrong_service = block_on(world.services.update_backup(
        &team(),
        &ServiceId::parse("svc_nobody").unwrap(),
        &pending.id,
        patch,
    ))
    .unwrap();
    assert!(wrong_service.is_none(), "wrong service must not mutate the backup");

    let done = block_on(m.complete_backup(&team(), "shop-db", &pending.id, 42)).unwrap();
    assert_eq!(done.status.as_str(), "complete");
}

#[test]
fn links_database_url_and_starts_backup_for_seeded_service() {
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

    let backup = crate::ConfigureBackup {
        endpoint: "https://s3.example.com".into(),
        region: "auto".into(),
        bucket: "backups".into(),
        prefix: Some("weft".into()),
        access_key: "AKIAEXAMPLE".into(),
        secret: "secret-key-value".into(),
        schedule: None,
    };
    block_on(m.configure_backup(&team(), "shop-db", backup)).unwrap();
    let pending = block_on(m.backup(&team(), "shop-db")).unwrap();
    assert_eq!(pending.status.as_str(), "pending");
    let done = block_on(m.complete_backup(&team(), "shop-db", &pending.id, 42)).unwrap();
    assert_eq!(done.status.as_str(), "complete");
    block_on(m.restore(&team(), "shop-db", pending.id.as_str())).unwrap();
}
