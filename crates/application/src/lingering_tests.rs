//! What a server forwards once a production moved off it: its custom domains that reached it by its address, for as
//! long as the server is the team's.

use std::time::Duration;

use weft_domain::{CustomDomain, failover};
use weft_ports::DomainStore;

use super::*;

/// srv_1 runs `shop`, with the apex `shop.example`, and `docs`, with no domain; srv_2 has room for both.
fn pinned() -> World {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 4096);
    world.runs("shop", "srv_1");
    world.runs("docs", "srv_1");
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.add(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    world
}

impl World {
    fn lingering(&self) -> Vec<(String, String, String, Vec<String>)> {
        let team = self.moving().team;
        let projects = block_on(self.projects.list(team)).unwrap();
        let servers = block_on(self.servers.list(team)).unwrap();
        let placements = block_on(self.servers.placements()).unwrap();
        let found = block_on(self.moving().lingering(&projects, &servers, &placements)).unwrap();
        found
            .into_iter()
            .map(|l| {
                let domains = l.domains.iter().map(ToString::to_string).collect();
                (l.from.to_string(), l.to.to_string(), l.project.to_string(), domains)
            })
            .collect()
    }

    /// The move booked off srv_1 most recently.
    fn booked_next(&self) -> MoveId {
        let off = block_on(self.servers.moves_off(&server("srv_1"))).unwrap();
        let next = off.into_iter().next().unwrap();
        assert_eq!((next.project.as_str(), next.phase), ("shop", MovePhase::Booked));
        next.id
    }

    /// The move goes the whole way: staged, handed over, running, led, its names moved, and its
    /// forwarding window over.
    fn moved(&self, id: &MoveId) {
        for (from, step) in
            [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
        {
            assert!(self.report(from, id, step));
        }
        assert!(self.lead(LedBy::Anything));
        assert!(block_on(self.servers.names_moved(id, self.clock.now())).unwrap());
        assert!(self.lingering().is_empty(), "a move in flight forwards through its own window");
        self.clock.advance(Duration::from_secs(11 * 60));
        for (server, memory_mb) in [("srv_1", 2048), ("srv_2", 4096)] {
            self.connected(server, memory_mb);
        }
        self.step();
        assert_eq!(self.phase(id), MovePhase::Done);
    }
}

#[test]
fn the_server_a_pinned_production_left_forwards_its_domains_after_the_move() {
    let world = pinned();
    let docs = world.drain("srv_1").unwrap().moving.unwrap();
    assert_eq!(docs.project.as_str(), "docs");
    world.moved(&docs.id);
    assert!(world.lingering().is_empty(), "docs has no domain to forward");
    let shop = world.booked_next();
    world.moved(&shop);
    assert_eq!(world.where_is("shop"), "srv_2");
    let forwards =
        vec![("srv_1".to_owned(), "srv_2".to_owned(), "shop".to_owned(), vec!["shop.example".to_owned()])];
    assert_eq!(world.lingering(), forwards, "only shop, which a domain reaches by srv_1's address");
}

#[test]
fn nothing_lingers_once_the_domain_goes_production_comes_back_or_the_server_is_removed() {
    let world = pinned();
    let docs = world.drain("srv_1").unwrap().moving.unwrap();
    world.moved(&docs.id);
    let shop = world.booked_next();
    world.moved(&shop);
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.remove(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    assert!(world.lingering().is_empty(), "no domain left to forward");
    block_on(world.domains.add(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    assert_eq!(world.lingering().len(), 1);
    block_on(world.servers.retire(&server("srv_1"))).unwrap();
    assert!(world.lingering().is_empty(), "a removed server forwards nothing");
}

#[test]
fn a_move_a_failure_ended_after_its_switch_leaves_its_domains_on_the_server_it_left() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 4096);
    world.runs("shop", "srv_1");
    let apex = CustomDomain::parse("shop.example", &[]).unwrap();
    block_on(world.domains.add(&ProjectId::parse("shop").unwrap(), &apex)).unwrap();
    let shop = world.drain("srv_1").unwrap().moving.unwrap();
    for (from, step) in [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped)] {
        assert!(world.report(from, &shop.id, step));
    }
    assert_eq!((world.where_is("shop"), world.phase(&shop.id)), ("srv_2".to_owned(), MovePhase::Switched));
    world.clock.advance(Duration::from_secs(31));
    world.connected("srv_1", 2048);
    world.connected("srv_3", 4096);
    let placed = block_on(world.servers.placements()).unwrap().remove(0);
    let now = world.clock.now();
    let to = server("srv_3");
    let failing =
        world.servers.fail_over(&placed, &to, placed.memory_mb, failover::cutoff(now), now, "srv_2 failed");
    assert!(block_on(failing).unwrap(), "srv_2 failed with shop on it");
    assert_eq!(world.phase(&shop.id), MovePhase::Cancelled);
    let forwards =
        vec![("srv_1".to_owned(), "srv_3".to_owned(), "shop".to_owned(), vec!["shop.example".to_owned()])];
    assert_eq!(world.lingering(), forwards, "the apex still reaches srv_1, which sends it on to srv_3");
}
