//! What a look goes by where it waits ten seconds for its turn at the stores (decision 1288).

use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};

use weft_domain::machine_name;
use weft_ports::ProviderError;

use super::*;
use crate::autoscale_reads::{OLD_AFTER, PoolRows};
use crate::autoscale_turns::{Comes, Turns};

/// The first turn comes after ten seconds, in which a person drains `server`. The look then has it, and waits no more.
#[derive(Debug)]
struct TenSeconds<'a> {
    clock: &'a ManualClock,
    servers: &'a MemoryServers,
    server: &'a ServerId,
    asked: AtomicUsize,
}

impl Turns for TenSeconds<'_> {
    fn comes(&self) -> Comes<'_> {
        if self.asked.fetch_add(1, Ordering::Relaxed) == 0 {
            self.clock.advance(Duration::from_secs(10));
            let (from, to) = (Standing::Active, Standing::Draining);
            assert!(block_on(self.servers.stand(self.server, from, to, false)).unwrap());
        }
        Box::pin(std::future::ready(()))
    }
}

/// A look at a pool with `made` in it, by rows that are `age` old: what it wrote, how often it read again, and how often it
/// asked for its turn.
fn looked(world: &World, made: &ServerId, age: Duration) -> (Vec<String>, usize, usize) {
    let read = || {
        PoolRows::read(&world.clouds, &world.servers, &world.activity, &world.clock, from_ref(&world.team))
    };
    let rows = block_on(read()).unwrap();
    world.clock.advance(age);
    let turns =
        TenSeconds { clock: &world.clock, servers: &world.servers, server: made, asked: AtomicUsize::new(0) };
    let autoscaling = Autoscaling { turns: &turns, ..world.autoscaling() };
    let before = world.clouds.looks();
    let looked = block_on(autoscaling.tick_on(&rows, read, |_| Some(&world.cloud), &test_release())).unwrap();
    assert_eq!(looked.failed, [""; 0]);
    let wrote = looked.wrote.into_iter().map(|entry| entry.what).collect();
    (wrote, world.clouds.looks() - before, turns.asked.into_inner())
}

/// Old as the look begins, or once its turn to act has come: by the rows as they were it would drain the server, which the
/// store refuses. The rows it reads after the wait are as old as that read and no older, so it reads them once.
#[test]
fn a_look_that_waited_ten_seconds_for_its_turn_goes_by_what_is_there_then_and_reads_it_once() {
    for age in [Duration::ZERO, OLD_AFTER] {
        let world = World::new(4096, "2", ScalingMode::On);
        let made = world.made_and_called_in(4096);
        let (wrote, read_again, _) = looked(&world, &made.id, age);
        assert_eq!(wrote, [format!("destroyed {} in hetzner", made.id)], "{age:?}");
        assert_eq!(read_again, 1, "{age:?}");
    }
}

/// Its cloud is asked to destroy a retired server by rows of the time its turn came.
#[test]
fn an_upkeep_that_is_due_waits_for_its_turn_before_it_looks_how_old_its_rows_are() {
    let world = World::new(4096, "4", ScalingMode::On);
    let (kept, made) = (world.made_and_called_in(4096), world.made_and_called_in(4096));
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(block_on(world.servers.stand(&kept.id, active, draining, false)).unwrap());
    assert!(block_on(world.servers.retire(&kept.id)).unwrap());
    let busy = ProviderError::Unavailable("timed out".to_owned());
    world.cloud.refuse_to_destroy(&machine_name(&kept.id), busy);
    let (wrote, read_again, _) = looked(&world, &made.id, Duration::ZERO);
    assert!(wrote[0].starts_with(&format!("retired {}, which", kept.id)), "{wrote:?}");
    assert_eq!((&wrote[1..], read_again), (&[format!("destroyed {} in hetzner", made.id)][..], 1));
}

#[test]
fn a_look_with_fresh_rows_and_nothing_to_do_waits_for_no_turn() {
    let world = World::new(4096, "2", ScalingMode::On);
    assert_eq!(looked(&world, &id("srv_own"), Duration::ZERO), (vec![], 0, 0));
}
