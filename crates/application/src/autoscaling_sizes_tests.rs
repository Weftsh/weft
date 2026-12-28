//! No server is added for an app that a server Weft made could not hold (decision 1678). The provider lists 4096 MB for
//! the account's size, so one that has not called in yet is taken to have 3584.

use weft_domain::MemoryFigure;

use super::*;

impl World {
    /// `World::new`, whose own server has 1024 MB, all free, and an agent that takes figures: short of memory for no app
    /// that asks for less.
    fn roomy(limit: &str, mode: ScalingMode) -> Self {
        let world = Self::new(1024, limit, mode);
        world.reports(&id("srv_own"), 1024);
        world
    }

    fn reports(&self, server: &ServerId, memory_mb: u64) {
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.5.0", Some(memory_mb)) };
        block_on(self.servers.seen(server, &self.team, &report, self.clock.now())).unwrap();
    }

    /// A new project's production, of `memory_mb`, waits for a server.
    fn waits_with(&self, project: &str, memory_mb: u64) {
        self.waiting_build(&TeamId::first(), project);
        self.is_set_to(project, memory_mb);
    }

    fn is_set_to(&self, project: &str, memory_mb: u64) {
        let asks = MemoryFigure::parse(&memory_mb.to_string()).unwrap();
        let mut set = |settings: &mut weft_ports::Settings| {
            settings.memory.production = asks;
            true
        };
        block_on(self.projects.change_settings(&ProjectId::parse(project).unwrap(), &mut set)).unwrap();
    }

    /// The next look, past the cooldown, `servers` having called in again.
    fn looks_later(&self, servers: &[(&ServerId, u64)]) -> Option<Activity> {
        self.clock.advance(Duration::from_secs(301));
        self.reports(&id("srv_own"), 1024);
        servers.iter().for_each(|(server, memory_mb)| self.reports(server, *memory_mb));
        self.tick()
    }

    /// How often the provider was asked for its sizes in one look.
    fn asked_in_a_look(&self) -> u32 {
        let before = self.cloud.asked_for_sizes();
        self.tick();
        self.cloud.asked_for_sizes() - before
    }

    fn place_on(&self, server: &ServerId, project: &str, memory_mb: u64) {
        let project = ProjectId::parse(project).unwrap();
        let (server, placed_at) = (server.clone(), self.clock.now());
        let placed = Placement { project, environment: EnvTarget::Production, server, memory_mb, placed_at };
        block_on(self.servers.place(placed)).unwrap().expect("it has room");
    }
}

#[test]
fn of_two_waiting_apps_adds_a_server_for_the_one_it_would_hold() {
    let world = World::roomy("3", ScalingMode::On);
    world.waits_with("prj_large", 8192);
    assert_eq!(world.tick(), None, "none would hold it");
    world.waits_with("prj_small", 2048);
    let entry = world.tick().expect("it acts");
    assert!(entry.done && entry.what.starts_with("added srv_"), "{entry:?}");
    assert!(entry.why.starts_with("apps waiting for a server need 2048 MB"), "{}", entry.why);
}

/// A server of the size reports 3900 MB, and its row goes with it. Taken at the 4096 it is sold as, an app of 4000 would
/// have one made and destroyed for ever.
#[test]
fn makes_no_server_again_and_again_for_an_app_just_too_large() {
    let world = World::roomy("3", ScalingMode::On);
    world.waits_with("prj_1", 4000);
    assert_eq!(world.tick(), None, "before any has reported");
    let made = world.made_and_called_in(3900);
    let left = [world.tick(), world.tick()].map(|entry| entry.expect("it acts").what);
    assert_eq!(left[1], format!("destroyed {} in hetzner", made.id), "it runs nothing: {left:?}");
    for _ in 0..3 {
        assert_eq!(world.looks_later(&[]), None, "after it was destroyed");
    }
    assert_eq!(world.machines(), 0);
}

#[test]
fn adds_one_server_for_an_app_that_then_fits_on_it() {
    let world = World::roomy("3", ScalingMode::On);
    world.waits_with("prj_1", 3500);
    assert!(world.tick().expect("it acts").done);
    let made = block_on(world.clouds.servers(&world.team)).unwrap().remove(0).id;
    world.reports(&made, 3900);
    world.place_on(&made, "prj_1", 3500);
    assert_eq!(world.looks_later(&[(&made, 3900)]), None);
    assert_eq!(world.machines(), 1);
}

#[test]
fn asks_the_provider_once_a_look_and_only_for_an_app_without_room() {
    let world = World::roomy("3", ScalingMode::On);
    assert_eq!(world.asked_in_a_look(), 0, "nothing waits");
    world.waits_with("prj_1", 512);
    assert_eq!(world.asked_in_a_look(), 0, "it has room");
    world.waits_with("prj_2", 8192);
    world.waits_with("prj_3", 9000);
    assert_eq!([world.asked_in_a_look(), world.asked_in_a_look()], [1, 1], "two have none");
    let made = world.made_and_called_in(3900);
    world.place_on(&made.id, "prj_9", 3000);
    assert_eq!(world.asked_in_a_look(), 0, "one of that size has reported");
}

/// As before anybody knew the size: the look goes on, and what the provider says is said as it is asked for the server.
#[test]
fn counts_every_app_while_the_provider_does_not_answer() {
    let world = World::roomy("3", ScalingMode::DryRun);
    world.waits_with("prj_1", 8192);
    world.cloud.renew_token("another-token");
    let looked = world.look(|_| Some(&world.cloud));
    let said: Vec<_> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
    assert_eq!(said, ["would add a server in hetzner"], "{looked:?}");
}

#[test]
fn a_dry_run_says_nothing_of_an_app_no_server_would_hold() {
    let world = World::roomy("3", ScalingMode::DryRun);
    world.waits_with("prj_1", 8192);
    assert_eq!(world.tick(), None);
    world.is_set_to("prj_1", 2048);
    assert_eq!(world.tick().expect("it says").what, "would add a server in hetzner");
}

#[test]
fn an_app_no_server_would_hold_is_no_reason_to_say_the_account_is_full() {
    let world = World::roomy("1", ScalingMode::On);
    world.confirm_an_address();
    let made = world.made_and_called_in(3900);
    world.reports(&made.id, 3900);
    world.place_on(&made.id, "prj_9", 3000);
    world.waits_with("prj_1", 8192);
    assert_eq!(world.tick(), None);
    assert_eq!(world.alerts(), Vec::<String>::new());
    world.is_set_to("prj_1", 2048);
    let held = world.tick().expect("a larger limit would help it").what;
    assert!(held.starts_with("held at the limit of 1 server"), "{held}");
    assert_eq!(world.alerts(), [held]);
}

/// The app runs on the team's own server, which has less than a deploy of it that waits needs, as the last turn of the
/// moves loop left it.
#[test]
fn an_app_that_outgrew_every_server_gets_one_and_at_the_limit_a_hold_that_is_mailed() {
    for (limit, said) in [("2", "added srv_"), ("1", "held at the limit of 1 server")] {
        let world = World::roomy(limit, ScalingMode::On);
        world.confirm_an_address();
        if limit == "1" {
            let made = world.made_and_called_in(3900);
            world.reports(&made.id, 3900);
            world.place_on(&made.id, "prj_9", 3000);
        }
        world.waits_with("prj_1", 2048);
        world.place_on(&id("srv_own"), "prj_1", 512);
        let look = |still_short: &[StillShort]| {
            // With a bucket, another server gets its build.
            let looks = Autoscaling { bucket: Some(true), still_short, ..world.autoscaling() };
            block_on(looks.tick(|_| Some(&world.cloud), &test_release())).unwrap().wrote.pop()
        };
        assert_eq!(look(&[]), None, "the list has nothing yet");
        let placements = block_on(world.servers.placements()).unwrap();
        let placed = placements.into_iter().find(|p| p.server == id("srv_own")).unwrap();
        let list = [StillShort { placed, cancelled: Vec::new() }];
        let entry = look(&list).expect("it acts, or says why not");
        assert!(entry.what.starts_with(said), "{entry:?}");
        assert!(entry.why.starts_with("apps waiting for a server need 2048 MB"), "{}", entry.why);
        assert_eq!(world.alerts(), [entry.what]);
        assert_eq!(look(&list), None, "once");
    }
}

/// The account's size was made smaller since the server was made, which had 16384 MB. It is being drained and still runs an
/// app, and has the only room for another.
#[test]
fn keeps_a_server_it_drains_for_an_app_too_large_for_a_new_one() {
    for mode in [ScalingMode::On, ScalingMode::DryRun] {
        let world = World::roomy("3", mode);
        let made = world.made_and_called_in(16384).id;
        world.reports(&made, 16384);
        world.place_on(&made, "prj_9", 512);
        assert!(block_on(world.servers.stand(&made, Standing::Active, Standing::Draining, true)).unwrap());
        let account = block_on(world.clouds.accounts(&world.team)).unwrap().remove(0);
        assert!(block_on(world.clouds.set_size(&account, Some("small".to_owned()), None)).unwrap());
        world.waits_with("prj_1", 8192);
        let entry = world.tick().expect("it acts, or says what it would do");
        let (what, standing) = match mode {
            ScalingMode::On => (format!("kept {made}, which was being removed"), Standing::Active),
            _ => (format!("would keep {made}, which was being removed"), Standing::Draining),
        };
        assert_eq!(entry.what, what);
        assert!(entry.why.starts_with("apps waiting for a server need 8192 MB"), "{}", entry.why);
        assert_eq!((world.standing(&made), world.machines()), (standing, 1), "none is added");
    }
}

/// Whichever of the two has the lower id, which the provider's order says nothing of.
#[test]
fn of_two_servers_it_drains_it_keeps_the_one_with_room_for_the_app() {
    for sizes in [[2048, 16384], [16384, 2048]] {
        let world = World::roomy("3", ScalingMode::On);
        let made = sizes.map(|mb| (mb, world.made_and_called_in(mb).id));
        for (n, (mb, id)) in made.iter().enumerate() {
            world.reports(id, *mb);
            world.place_on(id, &format!("prj_{}", n + 8), 512);
            assert!(block_on(world.servers.stand(id, Standing::Active, Standing::Draining, true)).unwrap());
        }
        let account = block_on(world.clouds.accounts(&world.team)).unwrap().remove(0);
        assert!(block_on(world.clouds.set_size(&account, Some("small".to_owned()), None)).unwrap());
        world.waits_with("prj_1", 8192);
        let entry = world.tick().expect("it keeps one");
        for (mb, id) in &made {
            let standing = if *mb == 16384 { Standing::Active } else { Standing::Draining };
            assert_eq!(world.standing(id), standing, "{mb} MB: {}", entry.what);
        }
        assert_eq!(world.machines(), 2, "none is added");
    }
}

#[path = "autoscaling_waits_for_memory_tests.rs"]
mod waits_for_memory;
