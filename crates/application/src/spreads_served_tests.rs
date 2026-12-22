use weft_adapter_fakes::{MemoryDeployments, MemoryServers};
use weft_domain::{
    AgentReport, EnvTarget, Placement, ProductionAlias, RevisionId, RevisionStatus, ServerApp, ServerId,
    ServerTls, Spread, TeamId, Timestamp, failover,
};
use weft_ports::{ServerStore, SpreadStore};
use weft_testkit::block_on;

use super::*;

const NOW: Timestamp = Timestamp::from_millis(600_000);

#[derive(Default)]
struct World {
    servers: MemoryServers,
    deployments: MemoryDeployments,
}

fn id(text: &str) -> ProjectId {
    ProjectId::parse(text).unwrap()
}

fn server(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

impl World {
    /// `project`'s production placed on srv_a, live at `current`, and spread to srv_b.
    fn spread(&self, project: &str, current: &str) {
        let team = TeamId::first();
        for on in ["srv_a", "srv_b"] {
            let report = AgentReport::new("0.1.0", Some(4096));
            block_on(self.servers.seen(&server(on), &team, &report, NOW)).unwrap();
        }
        let home = Placement {
            project: id(project),
            environment: EnvTarget::Production,
            server: server("srv_a"),
            memory_mb: 512,
            placed_at: NOW,
        };
        block_on(self.servers.place(home)).unwrap();
        let mut alias = ProductionAlias::default();
        alias.promote(&RevisionId::parse(current).unwrap(), RevisionStatus::Ready, 0).unwrap();
        block_on(self.deployments.save_alias(&id(project), &alias, 0)).unwrap();
        let made = Spread {
            team,
            project: id(project),
            server: server("srv_b"),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: NOW,
            left_at: None,
        };
        assert!(block_on(self.servers.spread(made, failover::cutoff(NOW))).unwrap());
    }

    fn said(&self, on: &str, apps: &[(&str, &str, Awake)]) -> Vec<ProjectId> {
        let apps = apps
            .iter()
            .map(|(project, revision, awake)| ServerApp {
                project: id(project),
                revision: (*revision).to_owned(),
                awake: *awake,
                last_visit: None,
                freeze_after: None,
                stands_in_for: None,
            })
            .collect();
        let said = ServerApps { server: server(on), at: NOW, apps, tls: ServerTls::default() };
        block_on(SpreadsServed { servers: &self.servers, deployments: &self.deployments }.said(&said))
            .unwrap()
    }

    fn phase(&self, project: &str) -> SpreadPhase {
        let spreads = block_on(self.servers.spreads()).unwrap();
        spreads.into_iter().find(|s| s.project == id(project)).unwrap().phase
    }
}

#[test]
fn a_spread_serves_once_its_server_says_the_productions_current_revision_runs_there() {
    let world = World::default();
    world.spread("shop", "rev_2");
    assert_eq!(world.said("srv_b", &[("shop", "rev_1", Awake::Running)]), [], "an older revision");
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Waking)]), [], "still starting");
    assert_eq!(world.said("srv_a", &[("shop", "rev_2", Awake::Running)]), [], "the home's word");
    assert_eq!(world.phase("shop"), SpreadPhase::Starting);
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Running)]), [id("shop")]);
    assert_eq!(world.phase("shop"), SpreadPhase::Serving);
    assert_eq!(world.said("srv_b", &[("shop", "rev_2", Awake::Running)]), [], "serving already");
}

#[test]
fn a_word_of_one_app_serves_no_other_apps_spread() {
    let world = World::default();
    world.spread("shop", "rev_2");
    world.spread("blog", "rev_9");
    assert_eq!(world.said("srv_b", &[("blog", "rev_2", Awake::Running)]), []);
    assert_eq!(world.said("srv_b", &[("blog", "rev_9", Awake::Running)]), [id("blog")]);
    assert_eq!((world.phase("shop"), world.phase("blog")), (SpreadPhase::Starting, SpreadPhase::Serving));
}
