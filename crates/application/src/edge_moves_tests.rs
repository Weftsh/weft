//! Which servers have a part in the edge while the provider moves its address (decision 0086, `EdgeAddressToldMC`): the
//! one it still routes the address to lost its part as soon as the record named another, and refused HTTPS for every app
//! it does not run while visitors went on arriving there.

use std::collections::BTreeSet;

use weft_domain::ServerLabel;
use weft_domain::edge::with_a_part;

use super::*;

impl World {
    /// Edge mode on, with one server for each of `memory`, the holder first and the standby after it.
    fn on(memory: &[u64]) -> (Self, Vec<ServerId>) {
        let world = Self::new(memory);
        world.enable().unwrap();
        let servers = world.made().into_iter().map(|made| made.id).collect();
        (world, servers)
    }

    fn drains(&self, server: &ServerId) {
        assert!(block_on(self.servers.stand(server, Standing::Active, Standing::Draining, false)).unwrap());
    }

    /// The servers with a part in the edge, as the next routing tables say.
    fn having(&self) -> Vec<ServerId> {
        let servers = block_on(self.servers.list(&self.team)).unwrap();
        let edge = block_on(self.edge().get()).unwrap().unwrap();
        with_a_part(&edge, &servers, &self.made()).into_iter().collect()
    }

    /// A pass whatever its provider answers.
    fn tries(&self) {
        self.choose();
        let _ = block_on(self.edge().bring_provider(&self.cloud));
    }

    fn does_not_answer(&self) {
        self.cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    }
}

#[test]
fn a_draining_holder_keeps_its_part_until_the_provider_has_moved_the_address() {
    for error in [
        ProviderError::Unavailable("the request timed out".to_owned()),
        ProviderError::Refused("no reserved_ip:update".to_owned()),
    ] {
        let (world, servers) = World::on(&[8192, 4096]);
        let (old, new) = (&servers[0], &servers[1]);
        world.cloud.fail_routing(Some(error.clone()));
        world.drains(old);
        for _ in 0..3 {
            world.tries();
            assert_eq!((world.pair().0.as_ref(), world.routed_to().as_ref()), (Some(new), Some(old)));
            assert_eq!(world.having(), servers, "visitors arrive at {old} still: {error}");
        }
        world.cloud.fail_routing(None);
        world.pass();
        assert_eq!(world.routed_to().as_ref(), Some(new));
        world.pass();
        assert_eq!(world.having(), std::slice::from_ref(new), "no visitor arrives at {old} any more");
        let leaving = world.made().remove(0);
        world.destroy(&leaving).unwrap();
    }
}

#[test]
fn both_servers_keep_their_part_where_the_answer_to_a_move_is_lost_until_a_pass_reads_where_the_address_is() {
    let (world, servers) = World::on(&[8192, 4096]);
    let (old, new) = (&servers[0], &servers[1]);
    let previews = BTreeSet::from([ServerLabel::parse("preview").unwrap()]);
    assert!(block_on(world.servers.label(&world.team, old, previews)).unwrap());
    world.cloud.lose_next_move();
    world.tries();
    assert_eq!(world.routed_to().as_ref(), Some(new));
    assert_eq!(world.having(), servers, "nothing says yet that the address left {old}");
    world.pass();
    assert_eq!(world.having(), std::slice::from_ref(new), "nor is a server that stays believed for ever");
}

/// `EdgeAddressToldMC.must-fail-heard`: nothing said that the address might be at the second server.
#[test]
fn a_new_holder_that_drains_before_its_move_was_heard_of_keeps_its_part() {
    let (world, servers) = World::on(&[8192, 4096, 2048]);
    world.drains(&servers[0]);
    world.cloud.lose_next_move();
    world.tries();
    assert_eq!(world.routed_to().as_ref(), Some(&servers[1]));
    world.drains(&servers[1]);
    world.choose();
    assert_eq!(world.pair().0.as_ref(), Some(&servers[2]));
    assert_eq!(world.having(), servers, "visitors arrive at {}", servers[1]);
    world.does_not_answer();
    world.tries();
    assert_eq!(world.having(), servers);
    world.cloud.fail_routing(None);
    world.pass();
    world.pass();
    assert_eq!(world.having(), [servers[2].clone()]);
}

/// `EdgeAddressToldMC.must-fail-accepted`: a provider's yes is not the move.
#[test]
fn a_holder_keeps_its_part_while_the_move_the_provider_said_yes_to_runs_and_once_it_failed() {
    let (world, servers) = World::on(&[8192, 4096]);
    let (old, new) = (&servers[0], &servers[1]);
    world.cloud.take_time_to_move();
    world.drains(old);
    world.pass();
    assert_eq!((world.routed_to().as_ref(), world.having()), (Some(old), servers.clone()));
    world.cloud.end_move(false);
    assert_eq!(world.having(), servers, "it failed, and the address is where it was");
    world.pass();
    world.cloud.end_move(true);
    assert_eq!((world.routed_to().as_ref(), world.having()), (Some(new), servers.clone()));
    world.pass();
    assert_eq!(world.having(), std::slice::from_ref(new));
}

/// `EdgeAddressToldMC.must-fail-two`: a third server is named while the move to the second runs.
#[test]
fn the_server_a_running_move_ends_at_has_its_part_once_a_third_is_named() {
    let (world, servers) = World::on(&[8192, 4096, 2048]);
    world.cloud.take_time_to_move();
    world.drains(&servers[0]);
    world.pass();
    world.drains(&servers[1]);
    world.tries();
    assert_eq!(world.pair().0.as_ref(), Some(&servers[2]));
    world.cloud.end_move(true);
    assert_eq!(world.routed_to().as_ref(), Some(&servers[1]));
    assert_eq!(world.having(), servers, "visitors arrive at {}", servers[1]);
    world.pass();
    world.cloud.end_move(true);
    world.pass();
    assert_eq!(world.having(), [servers[2].clone()]);
}

#[test]
fn the_server_an_address_no_server_can_hold_is_routed_to_keeps_its_part_until_it_is_destroyed() {
    let (world, servers) = World::on(&[8192, 4096]);
    servers.iter().for_each(|server| world.drains(server));
    for _ in 0..3 {
        world.pass();
        assert_eq!((world.pair(), world.having()), ((None, None), vec![servers[0].clone()]));
    }
    world.clock.advance(Duration::from_secs(120));
    let last = world.made().remove(0);
    world.destroy(&last).unwrap();
    assert_eq!(world.having(), []);
}

/// An edge from before Weft kept where its address may be routed says nothing of it until a pass has asked the provider,
/// whether or not a server can hold it.
#[test]
fn an_edge_from_before_this_was_kept_works_as_before_until_a_pass_has_asked_the_provider() {
    for memory in [&[8192, 4096][..], &[8192]] {
        let (world, servers) = World::on(memory);
        let edge = block_on(world.edge().get()).unwrap().unwrap();
        assert_eq!(edge.routes, [servers[0].clone()].into(), "as it is turned on");
        assert!(block_on(world.servers.edge_routes(&edge, &BTreeSet::new(), None)).unwrap());
        world.drains(&servers[0]);
        world.choose();
        assert_eq!(world.having(), servers[1..], "nothing says that the address is at {}", servers[0]);
        world.does_not_answer();
        world.tries();
        assert_eq!(world.having(), servers);
    }
}

/// Holders are chosen without the edge lock, so one may change between a pass's read of it and the move it asks for.
#[test]
fn a_move_is_asked_for_only_once_the_record_says_so() {
    let (world, servers) = World::on(&[8192, 4096, 2048]);
    world.drains(&servers[0]);
    world.choose();
    world.drains(&servers[1]);
    let (team, third) = (world.team.clone(), servers[2].clone());
    world.servers.after_the_next_look(move |store| {
        let chosen = block_on(store.choose_edge(&team, 2, Some(&third), None)).unwrap();
        assert!(matches!(chosen, EdgeWritten::Done(_)), "{chosen:?}");
    });
    block_on(world.edge().reconcile(&world.cloud, "provider-token", &world.made())).unwrap();
    assert_eq!(world.routed_to().as_ref(), Some(&servers[2]), "not to the one it read first");
    let edge = block_on(world.edge().get()).unwrap().unwrap();
    assert_eq!(edge.routes, [servers[0].clone(), servers[2].clone()].into());
}

impl World {
    fn record(&self) -> EdgeRecord {
        block_on(self.edge().get()).unwrap().unwrap()
    }

    /// Where the record says that the address rests, having been read there.
    fn rests_at(&self) -> Option<ServerId> {
        self.record().rests_at().cloned()
    }

    fn stands_active_again(&self, server: &ServerId) {
        assert!(block_on(self.servers.stand(server, Standing::Draining, Standing::Active, false)).unwrap());
    }
}

/// `EdgeAddressToldMC.must-fail-started`: the provider said yes to the first move, and nothing was read.
#[test]
fn an_address_rests_nowhere_after_turning_on_until_a_pass_has_read_it_at_the_holder() {
    let world = World::new(&[8192, 4096]);
    world.cloud.take_time_to_move();
    let on = world.enable().unwrap();
    let holder = world.id(0);
    assert_eq!((on.routes.clone(), on.rests_at()), ([holder.clone()].into(), None), "it is on its way");
    world.cloud.end_move(true);
    assert_eq!((world.routed_to().as_ref(), world.rests_at()), (Some(&holder), None), "nothing has read it");
    world.pass();
    assert_eq!(world.rests_at().as_ref(), Some(&holder));
    assert_eq!(world.record(), EdgeRecord { read_at: Some(holder), ..on }, "and nothing else changed");
}

#[test]
fn an_address_whose_first_move_failed_rests_nowhere_until_a_pass_has_read_it_at_the_holder() {
    let world = World::new(&[8192, 4096]);
    world.cloud.take_time_to_move();
    world.enable().unwrap();
    world.cloud.end_move(false);
    assert_eq!((world.routed_to(), world.rests_at()), (None, None));
    world.pass();
    assert_eq!(
        (world.routed_to(), world.rests_at()),
        (None, None),
        "it was at no server, and asked for again"
    );
    world.cloud.end_move(true);
    assert_eq!(world.rests_at(), None);
    world.pass();
    assert_eq!(world.rests_at(), Some(world.id(0)));
}

/// `EdgeAddressToldMC.must-fail-yes`: a provider's yes is not a read.
#[test]
fn an_address_rests_nowhere_from_when_another_holder_is_chosen_until_a_pass_has_read_it_there() {
    let (world, servers) = World::on(&[8192, 4096]);
    world.pass();
    assert_eq!(world.rests_at().as_ref(), Some(&servers[0]));
    world.cloud.take_time_to_move();
    world.drains(&servers[0]);
    world.choose();
    assert_eq!((world.pair().0.as_ref(), world.rests_at()), (Some(&servers[1]), None));
    assert_eq!(world.record().read_at.as_ref(), Some(&servers[0]), "a new holder leaves what was read");
    world.pass();
    assert_eq!((world.record().read_at, world.rests_at()), (None, None), "the provider said yes");
    world.cloud.end_move(true);
    assert_eq!((world.routed_to().as_ref(), world.rests_at()), (Some(&servers[1]), None));
    world.pass();
    assert_eq!(world.rests_at().as_ref(), Some(&servers[1]));
}

/// `EdgeAddressToldMC.must-fail-older`: the first server is named again while the address may be on its way to the second.
#[test]
fn an_address_does_not_rest_at_a_holder_named_again_after_a_move_away_was_asked_for() {
    let (world, servers) = World::on(&[8192, 4096]);
    let (first, second) = (&servers[0], &servers[1]);
    world.pass();
    world.cloud.take_time_to_move();
    world.drains(first);
    world.pass();
    world.stands_active_again(first);
    world.drains(second);
    world.choose();
    assert_eq!((world.pair().0.as_ref(), world.routed_to().as_ref()), (Some(first), Some(first)));
    assert_eq!((world.record().read_at, world.rests_at()), (None, None), "the move to {second} runs");
    world.cloud.end_move(true);
    assert_eq!((world.routed_to().as_ref(), world.rests_at()), (Some(second), None));
    world.pass();
    assert_eq!(world.rests_at(), None, "it is asked back");
    world.cloud.end_move(true);
    world.pass();
    assert_eq!(world.rests_at().as_ref(), Some(first));
}

/// An edge from before Weft kept it, and one whose record stands as the pass finds it.
#[test]
fn a_pass_writes_where_it_read_the_address_once() {
    let (world, servers) = World::on(&[8192, 4096]);
    let before = world.record();
    assert_eq!((before.routes.len(), before.read_at.as_ref()), (1, None));
    world.pass();
    let read = world.record();
    assert_eq!(read, EdgeRecord { read_at: Some(servers[0].clone()), ..before });
    let writes = world.servers.edge_routes_written();
    world.pass();
    world.pass();
    assert_eq!((world.record(), world.servers.edge_routes_written()), (read, writes), "nothing to write");
}

#[path = "edge_read_again_tests.rs"]
mod read_again;

#[path = "edge_resting_tests.rs"]
mod resting;
