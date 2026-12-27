//! A look at an edge address with no lock (`Edge::bring_unless_at_rest`): which edges it is for, and what it leaves to a
//! look under the lock.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::EdgeRead;

impl World {
    /// Edge mode on, and the address read at its holder.
    fn at_rest() -> (Self, Vec<ServerId>) {
        let (world, servers) = Self::on(&[8192, 4096]);
        world.pass();
        assert_eq!(world.rests_at().as_ref(), Some(&servers[0]));
        (world, servers)
    }

    /// `edge` as a pass reads it, with what the store has for its team.
    fn read(&self, edge: EdgeRecord) -> EdgeRead {
        block_on(EdgeRead::all(&self.clouds, vec![edge])).unwrap().remove(0)
    }

    fn looks(&self) -> Brought {
        block_on(self.edge().bring_unless_at_rest(&self.cloud, &self.read(self.record())))
    }

    /// Whether a look by `read` waits for the team's edge lock, and how often it asked where the address is before.
    fn waits_for_the_lock(&self, read: &EdgeRead) -> (bool, u32) {
        let held = block_on(self.servers.lock_edge(&self.team)).unwrap();
        let before = self.asked_where();
        let waits = {
            let edge = self.edge();
            let look = pin!(edge.bring_unless_at_rest(&self.cloud, read));
            look.poll(&mut Context::from_waker(Waker::noop())).is_pending()
        };
        block_on(self.servers.unlock_edge(held));
        (waits, self.asked_where() - before)
    }

    fn asked_where(&self) -> u32 {
        self.cloud.asked_of_address(&self.record().address_id).0
    }
}

#[test]
fn an_address_at_rest_is_looked_at_while_someone_else_holds_the_teams_edge_lock() {
    let (world, _) = World::at_rest();
    let (record, writes) = (world.record(), world.servers.edge_routes_written());
    assert_eq!(world.waits_for_the_lock(&world.read(world.record())), (false, 1));
    let Brought { changed, moving, told } = world.looks();
    assert_eq!((changed, moving, told), (false, false, Ok(None)));
    assert_eq!((world.record(), world.servers.edge_routes_written()), (record, writes), "nothing is written");
}

/// `EdgeAddressToldMC.must-fail-glanced`: the address is at the holder, and the record would name the other for ever.
#[test]
fn an_edge_whose_record_still_names_a_second_server_goes_the_way_with_the_lock() {
    let (world, servers) = World::at_rest();
    let both = servers.iter().cloned().collect();
    assert!(block_on(world.servers.edge_routes(&world.record(), &both, Some(&servers[0]))).unwrap());
    assert_eq!(world.routed_to().as_ref(), Some(&servers[0]));
    assert_eq!(world.waits_for_the_lock(&world.read(world.record())), (true, 0));
    assert_eq!(world.looks().told, Ok(None));
    assert_eq!(world.record().routes, [servers[0].clone()].into(), "the second is forgotten");
}

#[test]
fn an_edge_that_does_not_rest_goes_the_way_with_the_lock_and_no_question_is_asked_first() {
    let (world, _) = World::at_rest();
    let edge = || world.record();
    for (what, edge) in [
        ("no holder", EdgeRecord { holder: None, ..edge() }),
        ("just turned on, or a move asked for", EdgeRecord { read_at: None, ..edge() }),
        ("region not known", EdgeRecord { region: None, ..edge() }),
        ("turned off", EdgeRecord { ending: Some(world.clock.now()), ..edge() }),
    ] {
        assert_eq!(world.waits_for_the_lock(&world.read(edge)), (true, 0), "{what}");
    }
    let unconnected = block_on(EdgeRead::all(&MemoryClouds::default(), vec![edge()])).unwrap().remove(0);
    assert_eq!(world.waits_for_the_lock(&unconnected), (true, 0), "no account to ask with");
}

#[test]
fn an_address_somebody_moved_by_hand_is_moved_back_by_the_next_look() {
    let (world, servers) = World::at_rest();
    let away = world.made()[1].machine.clone().unwrap();
    block_on(world.cloud.route_address("provider-token", &world.record().address_id, away.as_str())).unwrap();
    assert_eq!(world.routed_to().as_ref(), Some(&servers[1]));
    let Brought { changed, moving, told } = world.looks();
    assert_eq!((changed, moving, told), (true, true, Ok(None)));
    assert_eq!((world.routed_to().as_ref(), world.having()), (Some(&servers[0]), servers.clone()));
    world.looks();
    assert_eq!(world.rests_at().as_ref(), Some(&servers[0]));
}

#[test]
fn an_address_the_provider_no_longer_has_is_said_and_mailed_once() {
    let (world, _) = World::at_rest();
    world.confirm_an_address();
    block_on(world.cloud.delete_address("provider-token", &world.record().address_id)).unwrap();
    let said = world.looks().told.unwrap().unwrap().what;
    assert!(said.contains(&world.record().address.to_string()), "{said}");
    assert_eq!(world.looks().told, Ok(None), "said once");
    let logged = block_on(world.activity.recent_by(&world.team, EDGE, 10)).unwrap();
    assert_eq!(logged.iter().filter(|entry| entry.what == said).count(), 1);
    assert_eq!(world.alerts(), [said], "and mailed");
}

#[test]
fn a_provider_that_is_unavailable_is_asked_once_and_one_that_refuses_again_under_the_lock() {
    let (world, _) = World::at_rest();
    let unavailable = ProviderError::Unavailable("the request timed out".to_owned());
    world.cloud.fail_asking(Some(unavailable.clone()));
    let before = world.asked_where();
    assert_eq!(world.looks().told, Err(EdgeError::Provider { kind: "hetzner", error: unavailable }));
    assert_eq!(world.asked_where() - before, 1);
    world.cloud.fail_asking(Some(ProviderError::Refused("the token was replaced".to_owned())));
    assert_eq!(world.waits_for_the_lock(&world.read(world.record())), (true, 1));
}

/// Each account opens with its own token alone, and both locks are held: a token of the other team would be refused, and
/// its look would then wait.
#[test]
fn each_teams_address_is_asked_about_with_its_own_teams_token() {
    let (world, _) = World::at_rest();
    let (team, cloud) = (TeamId::parse("team_two").unwrap(), FakeCloud::for_token("other-token"));
    let theirs = || Edge { team: &team, ..world.edge() };
    let (edge, kind) = (theirs(), CloudKind::Hetzner);
    let clouds = edge.cloud();
    block_on(clouds.connect(&cloud, kind, "fra1", "5", "other-token")).unwrap();
    let (made, _) = block_on(clouds.create_server(&cloud, kind, &test_release(), None)).unwrap();
    let report = AgentReport { edge_ready: true, ..AgentReport::new("0.1.0", Some(4096)) };
    block_on(world.servers.seen(&made.id, &team, &report, world.clock.now())).unwrap();
    block_on(edge.enable(&cloud, kind)).unwrap();
    block_on(edge.bring_provider(&cloud)).told.unwrap();

    let edges = block_on(world.servers.edges()).unwrap();
    let read = block_on(EdgeRead::all(&world.clouds, edges)).unwrap();
    let teams: Vec<&TeamId> = read.iter().map(EdgeRead::team).collect();
    assert_eq!(teams.len(), 2);
    for read in &read {
        let _held = block_on(world.servers.lock_edge(read.team())).unwrap();
        let (edge, cloud) =
            if read.team() == &team { (theirs(), &cloud) } else { (world.edge(), &world.cloud) };
        let look = pin!(edge.bring_unless_at_rest(cloud, read));
        let look = look.poll(&mut Context::from_waker(Waker::noop()));
        assert!(matches!(look, Poll::Ready(Brought { told: Ok(None), .. })), "{}: {look:?}", read.team());
    }
}
