//! A drain whose target's room another app took after it was chosen: the store refuses the move, and the drain's next
//! step looks again.

use weft_adapter_fakes::MemoryMarketplace;
use weft_domain::marketplace::MarketplaceService;
use weft_ports::MarketplaceStore;
use weft_testkit::marketplace_room::holding;

use super::*;

/// srv_1 draining with `shop` on it and srv_2 with 1 GB, which `blog` and `docs` fill right before the drain's next step
/// books `shop`'s move there, as another control plane may place them. Nothing is booked.
fn room_taken_before_the_drain_booked(world: &World) {
    world.connected("srv_1", 2048);
    world.connected("srv_2", 1024);
    world.runs("shop", "srv_1");
    assert!(
        block_on(world.servers.stand(&server("srv_1"), Standing::Active, Standing::Draining, false)).unwrap()
    );
    let at = world.clock.now();
    world.servers.before_the_next_booking(move |servers| {
        for name in ["blog", "docs"] {
            let project = ProjectId::parse(name).unwrap();
            let (environment, server) = (EnvTarget::Production, server("srv_2"));
            let theirs = Placement { project, environment, server, memory_mb: 512, placed_at: at };
            assert!(block_on(servers.place(theirs)).unwrap().is_some());
        }
    });
    assert!(!world.step(), "srv_2 was chosen, and is full by now");
    assert_eq!(world.where_is("blog"), "srv_2", "the room was taken as the move was booked");
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
    assert_eq!(world.standing("srv_1"), Standing::Draining, "the drain goes on");
}

#[test]
fn a_drain_whose_target_filled_up_chooses_another_server_at_its_next_step() {
    let world = World::new();
    world.connected("srv_3", 600);
    room_taken_before_the_drain_booked(&world);
    assert!(world.step());
    let moving = block_on(world.servers.moving()).unwrap();
    assert_eq!(moving.iter().map(|m| m.to.as_str()).collect::<Vec<_>>(), ["srv_3"]);
}

#[test]
fn a_drain_whose_only_target_filled_up_says_at_its_next_step_that_the_app_fits_nowhere() {
    let world = World::new();
    room_taken_before_the_drain_booked(&world);
    assert!(world.step());
    assert_eq!(world.standing("srv_1"), Standing::Active, "it takes apps again");
    let said = world.log().last().unwrap().clone();
    assert!(
        said.starts_with("drain: stopped draining srv_1 (shop's production fits on no other server"),
        "{said}"
    );
}

/// The store refuses a move that the server has no room for beside its service, so a drain that chose it would try again
/// and again.
#[test]
fn a_drain_moves_its_apps_to_the_server_without_a_service() {
    let world = World::new();
    world.connected("srv_1", 2048);
    let runs_services = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", Some(2048)) };
    for id in ["srv_2", "srv_3"] {
        block_on(world.servers.seen(&server(id), &world.team, &runs_services, world.clock.now())).unwrap();
    }
    let env = weft_adapter_fakes::MemoryEnv::default();
    let services = MemoryMarketplace::beside(&world.projects, &env, &world.activity, &world.servers);
    let db = MarketplaceService { team: world.team.clone(), ..holding("db", "srv_2", 512) };
    block_on(services.create(db)).unwrap();
    world.runs("shop", "srv_1");
    world.drain("srv_1").unwrap();
    let moving = block_on(world.servers.moving()).unwrap();
    assert_eq!(moving.iter().map(|m| m.to.as_str()).collect::<Vec<_>>(), ["srv_3"]);
}
