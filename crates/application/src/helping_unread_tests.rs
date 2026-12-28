//! `shop` moves, and what its production serves does not read back, as a row a later release wrote does not to this one
//! during a rollout: which server its deploy is for is not known, and that holds up `shop` alone.

use weft_domain::JobState;

use super::*;

/// `new` runs on `srv_1` beside `shop`, a deploy of each waits, `shop`'s the older, and `shop` moves.
fn both_wait(world: &World) -> [RevisionId; 2] {
    let app = Placement {
        project: project("new").id,
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 512,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(app)).unwrap();
    ["shop", "new"].map(|name| world.deploy(name))
}

/// The state and the attempts of each job of `shop`'s that waits, and whether it is a prebuild.
fn shops(world: &World) -> Vec<(JobState, u32, bool)> {
    let waiting = world.waiting().into_iter();
    waiting.map(|job| (job.lease.state.clone(), job.lease.attempts, job.kind.is_ahead())).collect()
}

fn fails(world: &World) {
    world.deployments.fail_reads(true);
    let claimed =
        block_on(world.builds().claim_for(&server("srv_2"), &TeamId::first(), true, &World::ours(), true));
    assert!(claimed.unwrap_err().error.to_string().contains("the connection was lost"));
    world.deployments.fail_reads(false);
}

#[test]
fn an_idle_server_passes_over_it_and_builds_the_next_ahead() {
    let world = World::new();
    let [_, new] = both_wait(&world);
    world.moves_shop();
    fails(&world);
    world.deployments.unread_alias(&project("shop").id, true);
    assert_eq!(world.given_ahead("srv_2"), Some(new));
    assert_eq!(shops(&world), [(JobState::Queued, 0, false)], "nothing is built ahead of it");
}

#[test]
fn a_build_server_leaves_its_prebuild_as_it_was_and_takes_the_next() {
    let world = World::labelled(["prod,preview", "build", "prod,preview"]);
    let [shop, new] = both_wait(&world);
    assert!(world.asks("srv_1").queued_ahead);
    world.moves_shop();
    fails(&world);
    world.deployments.unread_alias(&project("shop").id, true);
    let as_they_were = [(JobState::Queued, 0, false), (JobState::Queued, 0, true)];
    assert_eq!(shops(&world), as_they_were);
    assert_eq!((world.given_ahead("srv_2"), world.given_ahead("srv_2")), (Some(new), None));
    assert_eq!(shops(&world), as_they_were);
    world.deployments.unread_alias(&project("shop").id, false);
    assert_eq!(world.given_ahead("srv_2"), Some(shop));
}
