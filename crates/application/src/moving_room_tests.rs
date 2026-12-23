//! A drain whose target's room another app took after it was chosen: the store refuses the move, and the drain's next
//! step looks again.

use super::*;

/// srv_1 draining with `shop` on it and srv_2 with 1 GB, which `blog` and `docs` fill right after the drain's next look
/// at the servers, as another control plane may place them. Nothing is booked.
fn room_taken_as_the_drain_looked(world: &World) {
    world.connected("srv_1", 2048);
    world.connected("srv_2", 1024);
    world.runs("shop", "srv_1");
    assert!(
        block_on(world.servers.stand(&server("srv_1"), Standing::Active, Standing::Draining, false)).unwrap()
    );
    let at = world.clock.now();
    world.servers.after_the_next_look(move |servers| {
        for name in ["blog", "docs"] {
            let project = ProjectId::parse(name).unwrap();
            let (environment, server) = (EnvTarget::Production, server("srv_2"));
            let theirs = Placement { project, environment, server, memory_mb: 512, placed_at: at };
            assert!(block_on(servers.place(theirs)).unwrap().is_some());
        }
    });
    let booked = block_on(world.moving().next(&server("srv_1"), MoveCause::Drain, "octocat")).unwrap();
    assert_eq!(booked, None, "srv_2 was chosen, and is full by now");
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
    assert_eq!(world.standing("srv_1"), Standing::Draining, "the drain goes on");
}

#[test]
fn a_drain_whose_target_filled_up_chooses_another_server_at_its_next_step() {
    let world = World::new();
    world.connected("srv_3", 600);
    room_taken_as_the_drain_looked(&world);
    assert!(world.step());
    let moving = block_on(world.servers.moving()).unwrap();
    assert_eq!(moving.iter().map(|m| m.to.as_str()).collect::<Vec<_>>(), ["srv_3"]);
}

#[test]
fn a_drain_whose_only_target_filled_up_says_at_its_next_step_that_the_app_fits_nowhere() {
    let world = World::new();
    room_taken_as_the_drain_looked(&world);
    assert!(world.step());
    assert_eq!(world.standing("srv_1"), Standing::Active, "it takes apps again");
    let said = world.log().last().unwrap().clone();
    assert!(
        said.starts_with("drain: stopped draining srv_1 (shop's production fits on no other server"),
        "{said}"
    );
}
