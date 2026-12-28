//! How much memory an app has set aside with the server it moves to (decision 0257): a person's drain may give it less,
//! and says so, and the autoscaler never does.

use super::*;

/// srv_1 running shop's production with 2048 MB set aside, and `others`: each one's memory and whether its agent takes
/// figures.
fn shop_of_2048(others: &[(&str, u64, bool)]) -> World {
    let world = World::new();
    for (id, memory_mb, takes_memory) in [("srv_1", 4096, true)].iter().chain(others) {
        let report =
            AgentReport { takes_memory: *takes_memory, ..AgentReport::new("0.1.0", Some(*memory_mb)) };
        block_on(world.servers.seen(&server(id), &world.team, &report, world.clock.now())).unwrap();
    }
    let (project, placed_at) = (ProjectId::parse("shop").unwrap(), world.clock.now());
    let (environment, home) = (EnvTarget::Production, server("srv_1"));
    let shop = Placement { project, environment, server: home, memory_mb: 2048, placed_at };
    block_on(world.servers.place(shop)).unwrap().unwrap();
    // Placed already, so this makes the project alone.
    world.runs("shop", "srv_1");
    world
}

fn booked(world: &World) -> Vec<(String, u64)> {
    let moving = block_on(world.servers.moving()).unwrap();
    moving.iter().map(|m| (m.to.to_string(), m.memory_mb)).collect()
}

#[test]
fn a_persons_drain_goes_to_a_server_that_takes_figures_and_has_room_first() {
    let world = shop_of_2048(&[("srv_2", 8192, false), ("srv_3", 2100, true)]);
    world.drain("srv_1").unwrap();
    assert_eq!(booked(&world), [("srv_3".to_owned(), 2048)]);
    assert_eq!(world.log(), ["octocat: moving shop's production from srv_1 to srv_3 (srv_1 is draining)"]);
}

#[test]
fn a_persons_drain_goes_to_an_older_agent_when_no_other_has_room_and_says_what_the_app_has_there() {
    let world = shop_of_2048(&[("srv_2", 600, false), ("srv_3", 700, true)]);
    let moving = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert_eq!(booked(&world), [("srv_2".to_owned(), 512)]);
    assert_eq!(
        world.log(),
        [
            "octocat: moving shop's production from srv_1 to srv_2 (srv_1 is draining; it has 512 MB there and not 2048 \
          MB: srv_2's agent is from before memory settings)"
        ]
    );
    assert!(world.report("srv_2", &moving, MoveStep::Staged));
    assert!(world.report("srv_1", &moving, MoveStep::Stopped));
    let shop = block_on(world.servers.placements()).unwrap().remove(0);
    assert_eq!((shop.server.as_str(), shop.memory_mb), ("srv_2", 512));
}

#[test]
fn a_persons_drain_stops_when_neither_kind_has_room() {
    let world = shop_of_2048(&[("srv_2", 500, false), ("srv_3", 700, true)]);
    let refused = world.drain("srv_1").unwrap_err();
    assert!(matches!(refused, MoveError::FitsNowhere { .. }), "{refused}");
    assert_eq!((booked(&world), world.standing("srv_1")), (vec![], Standing::Active));
}

#[test]
fn the_autoscalers_drain_passes_by_a_server_that_would_give_the_app_less() {
    let drains = |world: &World| {
        let (cause, builds) = (MoveCause::Autoscaler, world.builds());
        block_on(world.moving().drain_for("srv_1", cause, "autoscaler", "", &builds))
    };
    let world = shop_of_2048(&[("srv_2", 8192, false)]);
    assert_eq!(
        drains(&world).unwrap_err().to_string(),
        "shop's production fits on no other server (srv_2 has room, but only for 512 MB and not 2048 MB: its agent is \
         from before memory settings): srv_1 keeps it"
    );
    assert_eq!((booked(&world), world.standing("srv_1")), (vec![], Standing::Active));
    let world = shop_of_2048(&[("srv_2", 8192, false), ("srv_3", 2100, true)]);
    drains(&world).unwrap();
    assert_eq!(booked(&world), [("srv_3".to_owned(), 2048)]);
}

#[test]
fn relief_books_what_the_app_needs_there_and_never_less_than_it_has() {
    let world = shop_of_2048(&[("srv_2", 8192, false), ("srv_3", 8192, true)]);
    let relieve = |to: &str| {
        let (shop, from, to) = (ProjectId::parse("shop").unwrap(), server("srv_1"), server(to));
        let builds = world.builds();
        block_on(world.moving().relieve(&from, &to, &shop, EnvTarget::Production, &builds, "")).unwrap()
    };
    assert_eq!(relieve("srv_2"), None, "its agent would hold shop to 512");
    assert_eq!(relieve("srv_3").map(|(moving, _)| moving.memory_mb), Some(2048));
}
