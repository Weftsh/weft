//! The last server that carried an edge address no other can take (decision 0086): resolvers answer with the address
//! for a while after the names left it, and until they stop, that server is the only one that answers there.

use super::*;

impl World {
    /// Edge mode on with one server, which a person takes out of the pool, and a pass that finds no other. Its names
    /// are `published` by Weft, or not.
    fn whose_last_server_leaves(published: bool) -> (Self, CloudServer) {
        let world = Self::new(&[8192]);
        world.enable().unwrap();
        let last = world.made().remove(0);
        assert!(
            block_on(world.servers.stand(&last.id, Standing::Active, Standing::Draining, false)).unwrap()
        );
        let refused = world.destroy(&last).unwrap_err().to_string();
        assert!(refused.contains("takes it off this server"), "{refused}");
        world.look(published);
        assert_eq!((world.pair(), world.routed_to()), ((None, None), Some(last.id.clone())));
        (world, last)
    }

    fn look(&self, published: bool) {
        let edge = Edge { published, ..self.edge() };
        block_on(edge.choose_servers()).unwrap();
        block_on(edge.bring_provider(&self.cloud)).unwrap();
    }

    fn after(&self, seconds: u64) -> &Self {
        self.clock.advance(Duration::from_secs(seconds));
        self
    }

    /// As a pass over the team's names records that none is at the address any more.
    fn names_left(&self) {
        let edge = block_on(self.edge().get()).unwrap().unwrap();
        assert!(block_on(self.servers.edge_names_left(&edge, self.clock.now())).unwrap());
    }
}

/// It was refused for ever: with no server left to route the address to, it stayed routed to the retired one, which its
/// provider went on billing.
#[test]
fn the_last_server_of_an_edge_is_destroyed_once_no_other_can_take_the_address() {
    let (world, last) = World::whose_last_server_leaves(false);
    world.look(false);
    world.after(120).destroy(&last).unwrap();
    assert!(world.made().is_empty(), "{} is billed no more", last.id);
    assert_eq!(world.cloud.addresses()[0].routed_to, None);
    let next = world.add("fra1", 4096);
    world.pass();
    assert_eq!((world.pair(), world.routed_to()), ((Some(next.clone()), None), Some(next)));
}

/// It went as soon as the edge had no holder, with Weft's names still at the address, or in resolvers that had just
/// read them there: nothing answered those visitors.
#[test]
fn the_last_server_of_an_edge_answers_there_until_resolvers_have_let_the_address_go() {
    let (world, last) = World::whose_last_server_leaves(true);
    let refused = || world.destroy(&last).unwrap_err().to_string();
    let said = format!(
        "{} carries the edge address 95.217.0.50: no other server can take it, so this one waits until resolvers have \
         let it go, two minutes after the last of Weft's names has left it, and {} can be destroyed then",
        last.id, last.id
    );
    assert_eq!(refused(), said);
    world.after(3_600).look(true);
    assert_eq!(refused(), said, "the names cannot be published, so visitors are led there still");
    world.names_left();
    world.after(119).look(true);
    assert!(refused().contains("until resolvers have let it go, at "), "{}", refused());
    world.after(1).look(true);
    world.destroy(&last).unwrap();
    assert!(world.made().is_empty(), "billed no more");
}

/// Resolvers have let it go once, and were sent there again since.
#[test]
fn a_server_that_took_the_address_again_waits_anew() {
    let (world, last) = World::whose_last_server_leaves(true);
    world.names_left();
    let other = world.add("fra1", 4096);
    world.look(true);
    assert_eq!((world.pair(), world.routed_to()), ((Some(other.clone()), None), Some(other.clone())));
    world.destroy(&last).unwrap();
    let other = world.made().remove(0);
    world.after(3_600).look(true);
    assert_eq!(world.pair(), (None, None), "{} went offline", other.id);
    assert!(world.destroy(&other).is_err(), "it answers at the address still");
}
