//! A server that is away and has a marketplace service: its apps go to other servers, and the service stays, with its
//! data (decision 2051).

use weft_adapter_fakes::{MemoryEnv, MemoryMarketplace};
use weft_domain::marketplace::{MarketplaceService, ServiceStatus};
use weft_ports::{MarketplaceStore, NewLink};
use weft_testkit::marketplace_room::holding;

use super::*;

#[test]
fn a_failed_servers_app_starts_elsewhere_and_its_service_is_as_it_was() {
    let world = two_servers();
    let services =
        MemoryMarketplace::beside(&world.projects, &MemoryEnv::default(), &world.activity, &world.servers);
    let report = AgentReport {
        runs_services: true,
        address: Some("203.0.113.1".parse().unwrap()),
        ..AgentReport::new("0.1.0", Some(4096))
    };
    block_on(world.servers.seen(&server("srv_a"), &world.team, &report, world.clock.now())).unwrap();
    let db = MarketplaceService {
        team: world.team.clone(),
        status: ServiceStatus::Running,
        ..holding("shop-db", "srv_a", 256)
    };
    block_on(services.create(db.clone())).unwrap();
    let link = NewLink {
        project: ProjectId::parse("shop").unwrap(),
        targets: [EnvTarget::Production].into(),
        variables: Vec::new(),
    };
    let before = block_on(services.link(&world.team, &db.name, link)).unwrap().unwrap().service;
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    let passed = world.pass();
    assert_eq!(passed.iter().map(|p| p.moved.len()).collect::<Vec<_>>(), [2]);
    assert_eq!(world.placed(), ["shop preview on srv_b", "shop production on srv_b"]);
    assert_eq!(block_on(services.of_team(&world.team)).unwrap(), [before]);
}
