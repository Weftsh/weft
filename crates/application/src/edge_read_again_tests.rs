//! The address read again soon after the provider said yes to a move (`Edge::read_again`), which asks for none and holds no
//! lock: what a pass says of such a move, and what the read makes of the record.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::ReadAgain;

impl World {
    /// What bringing the provider to the record came to: whether the tables say another server of the address, and
    /// whether a move is to be waited for.
    fn brings(&self) -> (bool, bool) {
        let brought = block_on(self.edge().bring_provider(&self.cloud));
        (brought.changed, brought.moving)
    }

    fn reads_again(&self) -> ReadAgain {
        block_on(self.edge().read_again(&self.cloud, CloudKind::Hetzner)).unwrap()
    }

    /// How often the provider was asked where the address is, and to move it.
    fn calls(&self) -> (u32, u32) {
        self.cloud.asked_of_address(&self.record().address_id)
    }
}

#[test]
fn a_pass_says_when_the_tables_change_and_when_a_move_is_to_be_waited_for() {
    let (world, servers) = World::on(&[8192, 4096]);
    assert_eq!(world.brings(), (true, false), "read at the holder for the first time");
    assert_eq!(world.brings(), (false, false), "as it was");
    let away = world.made()[1].machine.clone().unwrap();
    let route = |to: &str| {
        let id = world.record().address_id;
        block_on(world.cloud.route_address("provider-token", &id, to)).unwrap();
    };
    route(away.as_str());
    world.does_not_answer();
    assert_eq!(world.brings(), (true, false), "gone from the holder, and no yes to a move");
    assert_eq!(world.brings(), (false, false), "and still gone");
    world.cloud.fail_routing(None);
    world.cloud.lose_next_move();
    assert_eq!(world.brings(), (false, false), "the answer was lost");
    assert_eq!((world.rests_at(), world.brings()), (None, (true, false)), "it had moved it all the same");
    assert_eq!(world.rests_at().as_ref(), Some(&servers[0]));
    world.cloud.take_time_to_move();
    world.drains(&servers[0]);
    world.choose();
    assert_eq!(world.brings(), (false, true), "the choice said so already, and the provider said yes");
}

#[test]
fn a_read_after_a_move_asks_for_none_and_follows_the_holder() {
    let (world, servers) = World::on(&[8192, 4096, 2048]);
    world.pass();
    world.cloud.take_time_to_move();
    world.drains(&servers[0]);
    world.pass();
    let (reads, moves) = world.calls();
    let away = ReadAgain { changed: false, away: true };
    assert_eq!((world.reads_again(), world.rests_at()), (away, None));
    world.drains(&servers[1]);
    world.choose();
    world.cloud.end_move(true);
    assert_eq!(world.routed_to().as_ref(), Some(&servers[1]));
    assert_eq!((world.reads_again(), world.rests_at()), (away, None), "the third is the holder now");
    assert_eq!(world.having(), servers, "visitors arrive at {} still", servers[1]);
    assert_eq!(world.calls(), (reads + 2, moves));
    world.pass();
    world.cloud.end_move(true);
    assert_eq!(world.reads_again(), ReadAgain { changed: true, away: false });
    assert_eq!((world.rests_at().as_ref(), world.having()), (Some(&servers[2]), vec![servers[2].clone()]));
    let writes = world.servers.edge_routes_written();
    assert_eq!(world.reads_again(), ReadAgain { changed: false, away: false });
    assert_eq!(world.servers.edge_routes_written(), writes, "nothing to write");
}

#[test]
fn an_edge_that_is_off_or_in_another_cloud_is_not_read_again() {
    let (world, _) = World::on(&[8192, 4096]);
    let calls = world.calls();
    let nothing = ReadAgain { changed: false, away: false };
    assert_eq!(block_on(world.edge().read_again(&world.cloud, CloudKind::Vultr)).unwrap(), nothing);
    block_on(world.edge().disable()).unwrap();
    assert_eq!((world.reads_again(), world.calls()), (nothing, calls));
}

/// The provider may take half a minute to answer, and the lock is a connection to the database.
#[test]
fn an_address_is_read_again_while_someone_else_holds_the_teams_edge_lock() {
    let (world, _) = World::on(&[8192, 4096]);
    let _held = block_on(world.servers.lock_edge(&world.team)).unwrap();
    let edge = world.edge();
    let read = pin!(edge.read_again(&world.cloud, CloudKind::Hetzner));
    let read = read.poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(read, Poll::Ready(Ok(ReadAgain { changed: true, away: false }))), "{read:?}");
}

/// `EdgeAddressToldMC.must-fail-late`: it would say that the address rests at a server it has left.
#[test]
fn what_a_late_answer_says_is_not_written_once_another_server_holds_the_address() {
    let (world, servers) = World::on(&[8192, 4096]);
    let (reads, _) = world.calls();
    world.cloud.never_answer_for(&world.record().address_id);
    let edge = world.edge();
    let mut read = pin!(edge.read_again(&world.cloud, CloudKind::Hetzner));
    assert!(read.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
    world.cloud.answer_after_all();
    world.drains(&servers[0]);
    world.pass();
    world.pass();
    let (kept, writes) = (world.record(), world.servers.edge_routes_written());
    assert_eq!((world.rests_at().as_ref(), world.having()), (Some(&servers[1]), vec![servers[1].clone()]));
    let (before, _) = world.calls();
    assert!(before > reads);
    assert_eq!(block_on(read).unwrap(), ReadAgain { changed: false, away: false });
    assert_eq!((world.record(), world.servers.edge_routes_written()), (kept, writes), "it is as it was");
    assert_eq!(world.calls().0, before + 1, "asked again by the record as it is now");
}
