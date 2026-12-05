//! Where a drain stops: an app that fits nowhere, and, on the autoscaler's drain alone, a production a custom domain
//! pins to its server.

use std::time::Duration;

use weft_domain::CustomDomain;
use weft_ports::DomainStore;

use super::*;

/// Once srv_1's last app fits nowhere, the drain stops and says why; the apps already moved stay moved.
#[test]
fn a_drain_stops_where_the_next_app_fits_nowhere() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 512);
    world.runs("docs", "srv_1");
    world.runs("shop", "srv_1");
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        world.report(from, &docs, step);
    }
    world.step();
    assert_eq!(world.where_is("docs"), "srv_2");
    assert_eq!(world.where_is("shop"), "srv_1");
    assert_eq!(world.standing("srv_1"), Standing::Active, "it takes apps again");
    let said = world.log().last().unwrap().clone();
    assert!(
        said.starts_with("drain: stopped draining srv_1 (shop's production fits on no other server"),
        "{said}"
    );
    assert!(said.ends_with("srv_1 keeps it, and takes apps again)"), "{said}");
}

#[test]
fn the_autoscalers_drain_stops_at_a_production_a_custom_domain_pins_and_a_persons_does_not() {
    let world = pool();
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.add(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    let first = block_on(world.moving().drain_for("srv_1", MoveCause::Autoscaler, "autoscaler")).unwrap();
    let booked = first.moving.expect("docs moves first");
    assert_eq!(booked.project.as_str(), "docs");
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &booked.id, step));
    }
    assert!(block_on(world.servers.names_moved(&booked.id, world.clock.now())).unwrap());
    // No step ran in docs's forwarding window (the control plane was down, say): the step that ends it books next.
    world.clock.advance(Duration::from_secs(11 * 60));
    for (id, memory_mb) in [("srv_1", 2048), ("srv_2", 4096), ("srv_3", 2048)] {
        world.connected(id, memory_mb);
    }
    assert!(world.step(), "docs's move ends, and shop's would be next");
    assert_eq!(world.standing("srv_1"), Standing::Active, "the drain stopped at shop");
    assert_eq!(world.where_is("shop"), "srv_1");
    let log = world.log();
    let stopped = log.last().unwrap();
    assert!(
        stopped.starts_with("autoscaler: stopped draining srv_1 (shop's production has a custom domain"),
        "{log:?}"
    );
    let by_hand = world.drain("srv_1").unwrap();
    assert_eq!(
        by_hand.moving.map(|m| m.project.to_string()),
        Some("shop".to_owned()),
        "a person's drain moves it"
    );
}
