//! The kind of a server's processor decides who builds ahead for whom (decision 0094).

use weft_domain::{Arch, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement};
use weft_ports::MoveStore;

use super::*;

const KINDS: [Option<Arch>; 3] = [None, Some(Arch::X86_64), Some(Arch::Aarch64)];

impl World {
    /// `id` calls in and says its processor is of `arch`: a build server where its name says so.
    fn says(&self, id: &str, arch: Option<Arch>) {
        let builds_ahead = id.starts_with("srv_build");
        let report = AgentReport { arch, builds_ahead, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&server(id), &TeamId::first(), &report, self.clock.now())).unwrap();
        let labels = ServerLabel::parse_set(if builds_ahead { "build" } else { "prod,preview" }).unwrap();
        block_on(self.servers.label(&TeamId::first(), &server(id), labels)).unwrap();
    }

    /// What each of the two build servers is given, `srv_build` asking first.
    fn build_servers_ask(&self) -> [Option<Job>; 2] {
        ["srv_build", "srv_build2"].map(|id| self.asks(id).job)
    }
}

/// Queueing, waiting and claiming ask one question (`may_build_for`): for every kind the three servers may say, the
/// app's server waits exactly when one of the build servers is then given the prebuild, and it is one that may.
#[test]
fn the_apps_server_waits_only_for_a_prebuild_a_build_server_may_take() {
    for apps in KINDS {
        for one in KINDS {
            for other in KINDS {
                let world = World::new();
                world.says("srv_app", apps);
                world.says("srv_build", one);
                world.says("srv_build2", other);
                world.deploy();
                let asked = world.asks("srv_app");
                let given = world.build_servers_ask();
                let may = [one, other].map(|kind| kind.is_none() || apps.is_none() || kind == apps);
                let said = format!("{apps:?} with {one:?} and {other:?}");
                assert_eq!(asked.job.is_none(), may[0] || may[1], "{said}: waits");
                assert_eq!(asked.queued_ahead, may[0] || may[1], "{said}: queued");
                let expected = [may[0], !may[0] && may[1]];
                assert_eq!(given.map(|job| job.is_some()), expected, "{said}: given to the first that may");
            }
        }
    }
}

#[test]
fn of_two_build_servers_the_one_of_the_same_kind_gets_the_prebuild_whichever_asks_first() {
    for order in [["srv_build", "srv_build2"], ["srv_build2", "srv_build"]] {
        let world = World::new();
        world.says("srv_app", Some(Arch::X86_64));
        world.says("srv_build", Some(Arch::Aarch64));
        world.says("srv_build2", Some(Arch::X86_64));
        world.deploy();
        assert_eq!(world.asks("srv_app").job, None);
        let given = order.map(|id| (id, world.asks(id).job.is_some()));
        assert!(given.iter().all(|(id, given)| *given == (*id == "srv_build2")), "{given:?}");
    }
}

#[test]
fn a_prebuild_that_lost_its_last_build_server_of_its_kind_is_built_where_the_app_runs() {
    let world = World::new();
    world.deploy();
    assert_eq!(world.asks("srv_app").job, None, "queued before anybody said a kind");
    world.says("srv_app", Some(Arch::X86_64));
    world.says("srv_build", Some(Arch::Aarch64));
    assert_eq!(world.asks("srv_build").job, None, "it may not take what waits");
    assert!(world.asks("srv_app").job.is_some_and(|job| job.kind.is_deploy()), "and nobody waits for it");
}

/// An app with nothing routed yet builds for the server it moves to (`hand_to_move_target`): who may build ahead for it
/// goes by that server, as its own wait does.
#[test]
fn a_prebuild_of_an_app_on_its_way_is_for_the_server_it_moves_to() {
    let world = World::new();
    world.says("srv_app", Some(Arch::Aarch64));
    world.says("srv_build", Some(Arch::X86_64));
    world.deploy();
    let now = world.clock.now();
    let (project, environment) = (project().id, EnvTarget::Production);
    let placement = Placement {
        project: project.clone(),
        environment,
        server: server("srv_app"),
        memory_mb: 512,
        placed_at: now,
    };
    block_on(world.servers.place(placement)).unwrap();
    world.says("srv_target", Some(Arch::X86_64));
    let moving = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project,
        environment,
        from: server("srv_app"),
        to: server("srv_target"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: now,
        changed_at: now,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(moving)).unwrap());
    assert_eq!(world.asks("srv_app").job, None, "it is leaving");
    assert_eq!(world.asks("srv_target").job, None, "it waits for srv_build, of its own kind");
    assert!(world.asks("srv_build").job.is_some_and(|job| job.kind.is_ahead()));
}
