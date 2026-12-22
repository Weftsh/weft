//! What the autoscaler does to the pool is written with its entry or not done, where it reads when it last acted: a
//! change it could not write down would be followed by the next at once, and nobody could say when or why either was made.

use super::*;

impl World {
    /// Each server's standing, how many moves are in flight, and each spread.
    fn holds(&self) -> (Vec<Standing>, usize, Vec<(String, String, SpreadPhase)>) {
        let servers = block_on(self.servers.list(&self.team)).unwrap();
        let moving = block_on(self.servers.moving()).unwrap();
        (servers.iter().map(|s| s.standing).collect(), moving.len(), self.spreads())
    }
}

/// shop and blog on busy srv_own, and srv_two quiet: neither agent takes spreads, so an app moves.
fn busy_with_two_apps() -> World {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    for (app, percent) in [("shop", 60), ("blog", 30)] {
        world.used(&world.running(app, "srv_own"), "srv_own", percent);
    }
    world
}

/// The team's own server, and one Weft made that runs nothing.
fn with_an_empty_server() -> World {
    let world = World::new(4096, "2", ScalingMode::On);
    world.made_and_called_in(4096);
    world
}

/// `world`'s next step, which the log tells of as `told`, is not taken while the team's log takes nothing, and is once
/// it does.
fn waits_until_it_can_say(told: &str, world: impl Fn() -> World) {
    let untold = world();
    let held = untold.holds();
    untold.activity.refuse_for(&untold.team);
    // One account's failure ends no look: what it could not do is said beside what it did (`LookedAfter`).
    let looked = block_on(untold.autoscaling().tick(|_| Some(&untold.cloud), &test_release())).unwrap();
    assert!(looked.wrote.is_empty() && !looked.failed.is_empty(), "{told}: {looked:?}");
    assert_eq!(untold.holds(), held, "{told}: nothing changed that nobody can be told of");
    let world = world();
    let entry = world.tick().expect(told);
    assert!(entry.done && entry.what.starts_with(told), "{entry:?}");
    assert_ne!(world.holds(), held, "{told}");
}

#[test]
fn does_nothing_to_the_pool_that_it_cannot_write_down() {
    waits_until_it_can_say("draining srv_", with_an_empty_server);
    waits_until_it_can_say("moving shop's production from srv_own to srv_two", busy_with_two_apps);
    waits_until_it_can_say("spreading shop's production", || busy_shop(ScalingMode::On).0);
    let spread_as = |phase| move || quiet_after_spreading(phase);
    waits_until_it_can_say("stopped spreading shop's production", spread_as(SpreadPhase::Starting));
    waits_until_it_can_say("shop's production leaves srv_two", spread_as(SpreadPhase::Serving));
}

/// A machine its provider removed is not brought back: nothing is asked of the provider before the log says why.
#[test]
fn destroys_no_server_that_it_cannot_say_it_retired() {
    let world = with_an_empty_server();
    let draining = world.tick().expect("it drains");
    let held = world.holds();
    world.activity.refuse_for(&world.team);
    let looked = world.look(|_| Some(&world.cloud));
    assert!(looked.wrote.is_empty() && !looked.failed.is_empty(), "{looked:?}");
    assert_eq!((world.holds(), world.machines()), (held, 1), "after {}", draining.what);
}

/// A first boot that failed is told, or the server stands as it stood and the next look tells it: retired all the same,
/// it was destroyed at the next look, and nobody ever read that its agent never called in.
#[test]
fn gives_up_on_no_server_that_it_cannot_say_it_of() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    world.calls_in("srv_own", 2);
    let held = world.holds();
    world.activity.refuse_for(&world.team);
    block_on(world.autoscaling().tick(|_| Some(&world.cloud), &test_release())).unwrap_err();
    assert_eq!((world.holds(), world.machines()), (held, 1), "no record of it says that it is retired");
    let entries = MemoryActivity::default();
    let look = Autoscaling { activity: &entries, ..world.autoscaling() };
    for said in [format!("gave up on {}", made.id), format!("destroyed {} in hetzner", made.id)] {
        let looked = block_on(look.tick(|_| Some(&world.cloud), &test_release())).unwrap();
        assert_eq!(looked.wrote.iter().map(|entry| &entry.what).collect::<Vec<_>>(), [&said]);
    }
}
