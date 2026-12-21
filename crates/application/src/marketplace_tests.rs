use std::collections::BTreeMap;

use weft_adapter_fakes::{
    ManualClock, MemoryEnv, MemoryMarketplace, MemoryProjects, SequentialIds, TestSealer,
};
use weft_domain::TeamId;
use weft_domain::marketplace::ServiceStatus;
use weft_testkit::block_on;

use crate::projects::{NewProject, Projects};

use super::Marketplace;

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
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
        Self {
            services: MemoryMarketplace::default(),
            projects: MemoryProjects::default(),
            env: MemoryEnv::default(),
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
}

#[test]
fn provisions_neon_links_database_url_and_starts_backup() {
    let world = World::new();
    block_on(world.projects_api().create(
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
    let m = world.marketplace();
    assert!(m.catalog().iter().any(|c| c.id == "neon" && c.status == "available"));
    assert!(m.catalog().iter().any(|c| c.id == "svix" && c.recommended));

    let shown = block_on(m.provision(&team(), "neon", "shop-db", BTreeMap::new(), None)).unwrap();
    assert_eq!(shown.service.status, ServiceStatus::Provisioning);

    block_on(m.mark_running(&team(), "shop-db", weft_domain::ServerId::parse("srv_1").unwrap(), 5432))
        .unwrap();
    let linked = block_on(m.link(&team(), "shop-db", "shop", "production")).unwrap();
    assert_eq!(linked.projects.iter().map(|p| p.to_string()).collect::<Vec<_>>(), ["shop"]);

    let project = block_on(world.projects_api().get(&team(), "shop")).unwrap();
    let vars = crate::EnvVars { store: &world.env, sealer: &world.sealer, clock: &world.clock };
    let values = block_on(vars.values(&project.id, weft_domain::EnvTarget::Production)).unwrap();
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
    let debug = format!("{backup:?}");
    assert!(!debug.contains("secret-key-value"), "{debug}");
    assert!(!debug.contains("AKIAEXAMPLE"), "{debug}");
    block_on(m.configure_backup(&team(), "shop-db", backup)).unwrap();
    let pending = block_on(m.backup(&team(), "shop-db")).unwrap();
    assert_eq!(pending.status.as_str(), "pending");
    let done = block_on(m.complete_backup(&team(), "shop-db", &pending.id, 42)).unwrap();
    assert_eq!(done.status.as_str(), "complete");
    block_on(m.restore(&team(), "shop-db", pending.id.as_str())).unwrap();
}

#[test]
fn refuses_coming_soon_templates() {
    let world = World::new();
    let err =
        block_on(world.marketplace().provision(&team(), "svix", "hooks", BTreeMap::new(), None)).unwrap_err();
    assert!(err.to_string().contains("coming soon"));
}
