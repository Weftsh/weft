//! The autoscaler's drain moves an app only to a server not known to have another kind of processor (decision 0094);
//! a person's drain chooses among them all.

use weft_domain::Arch;

use super::*;

const X86: Option<Arch> = Some(Arch::X86_64);
const ARM: Option<Arch> = Some(Arch::Aarch64);

/// srv_1 runs `docs` and `shop`. srv_2 has the most room, and another kind of processor; srv_3 has `third`'s kind, and
/// room for `room_mb`.
fn mixed(third: Option<Arch>, room_mb: u64) -> World {
    let world = pool();
    for (id, memory_mb, arch) in [("srv_1", 2048, X86), ("srv_2", 8192, ARM), ("srv_3", room_mb, third)] {
        let report = AgentReport { arch, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(world.servers.seen(&server(id), &world.team, &report, world.clock.now())).unwrap();
    }
    world
}

fn drained_by(world: &World, cause: MoveCause) -> Result<Drained, MoveError> {
    block_on(world.moving().drain_for("srv_1", cause, "autoscaler", "", &world.builds()))
}

fn goes_to(drained: Drained) -> String {
    drained.moving.unwrap().to.to_string()
}

#[test]
fn the_autoscalers_drain_passes_by_a_server_known_to_differ() {
    for third in [X86, None] {
        assert_eq!(goes_to(drained_by(&mixed(third, 4096), MoveCause::Autoscaler).unwrap()), "srv_3");
    }
}

#[test]
fn a_persons_drain_chooses_as_it_did() {
    assert_eq!(goes_to(drained_by(&mixed(X86, 4096), MoveCause::Drain).unwrap()), "srv_2");
}

#[test]
fn the_autoscaler_keeps_a_server_whose_first_app_has_room_only_on_another_kind() {
    let world = mixed(ARM, 4096);
    let refused = drained_by(&world, MoveCause::Autoscaler).unwrap_err().to_string();
    assert_eq!(
        refused,
        "docs's production fits on no other server (srv_2 has room, but another kind of processor than srv_1): srv_1 \
         keeps it"
    );
    assert_eq!(world.standing("srv_1"), Standing::Active);
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

#[test]
fn the_autoscalers_drain_stops_at_a_later_app_with_room_only_on_another_kind() {
    // srv_3 has room for one app of the two.
    let world = mixed(X86, 600);
    let first = drained_by(&world, MoveCause::Autoscaler).unwrap().moving.unwrap();
    assert_eq!((first.project.as_str(), first.to.as_str()), ("docs", "srv_3"));
    assert!(world.report("srv_3", &first.id, MoveStep::Staged));
    assert!(world.report("srv_1", &first.id, MoveStep::Stopped));
    assert!(world.report("srv_3", &first.id, MoveStep::Running));
    for _ in 0..40 {
        world.clock.advance(Duration::from_secs(30));
        for (id, memory_mb, arch) in [("srv_1", 2048, X86), ("srv_2", 8192, ARM), ("srv_3", 600, X86)] {
            let report = AgentReport { arch, ..AgentReport::new("0.1.0", Some(memory_mb)) };
            block_on(world.servers.seen(&server(id), &world.team, &report, world.clock.now())).unwrap();
        }
        block_on(world.moving().step(false, &world.builds())).unwrap();
    }
    assert_eq!(world.where_is("shop"), "srv_1", "it stays");
    assert_eq!(world.standing("srv_1"), Standing::Active, "and its server takes apps again");
    let log = world.log().join("\n");
    assert!(
        log.contains(
            "autoscaler: stopped draining srv_1 (shop's production fits on no other server (srv_2 has room, but another \
             kind of processor than srv_1): srv_1 keeps it, and takes apps again)"
        ),
        "{log}"
    );
}
