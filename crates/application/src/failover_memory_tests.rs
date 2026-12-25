//! What the activity log says of a failed server's app that runs with less memory now (decision 0257).

use super::*;

/// shop's production, with 2048 MB set aside on srv_a, after srv_a failed and srv_b was left with `memory_mb`: what is
/// set aside for it there, and why, as told.
fn left_with(memory_mb: u64, takes_memory: bool) -> (u64, String) {
    let world = World::new();
    let calls = |id: &str, memory_mb, takes_memory| {
        let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(world.servers.seen(&server(id), &world.team, &report, world.clock.now())).unwrap();
    };
    calls("srv_a", 4096, true);
    let (project, placed_at) = (ProjectId::parse("shop").unwrap(), world.clock.now());
    let (environment, home) = (EnvTarget::Production, server("srv_a"));
    let shop = Placement { project, environment, server: home, memory_mb: 2048, placed_at };
    block_on(world.servers.place(shop)).unwrap().unwrap();
    // Placed already, so this makes the project alone.
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.clock.advance(Duration::from_secs(31));
    calls("srv_b", memory_mb, takes_memory);
    world.pass();
    assert_eq!(world.placed(), ["shop production on srv_b"]);
    (block_on(world.servers.placements()).unwrap()[0].memory_mb, world.told().remove(0))
}

#[test]
fn an_app_that_got_less_says_so_by_the_server_it_landed_on() {
    let (figure, why) = left_with(8192, false);
    assert_eq!(figure, 512);
    assert!(
        why.ends_with("; it has 512 MB there and not 2048 MB: srv_b's agent is from before memory settings)"),
        "{why}"
    );
    let (figure, why) = left_with(700, true);
    assert_eq!(figure, 512);
    let said =
        "; it has 512 MB there and not 2048 MB: no server has that much free. Deploy it again once one has)";
    assert!(why.ends_with(said), "{why}");
}

#[test]
fn an_app_that_kept_its_figure_says_nothing_of_memory() {
    let (figure, why) = left_with(2048, true);
    assert_eq!(figure, 2048);
    assert!(!why.contains(" MB"), "{why}");
}
