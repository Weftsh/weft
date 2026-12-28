//! What a look goes by where it waits ten seconds for its turn at the stores (decision 1288).

use std::slice::from_ref;
use std::sync::atomic::{AtomicUsize, Ordering};

use weft_domain::machine_name;
use weft_ports::ProviderError;

use super::*;
use crate::autoscale_reads::{OLD_AFTER, PoolRows};
use crate::autoscale_turns::{Comes, Turns};

/// The first turn comes after ten seconds, in which others do what `meanwhile` does. The look then has it, and waits no
/// more.
struct TenSeconds<'a, M> {
    clock: &'a ManualClock,
    meanwhile: M,
    asked: AtomicUsize,
}

impl<M> std::fmt::Debug for TenSeconds<'_, M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TenSeconds").field("asked", &self.asked).finish_non_exhaustive()
    }
}

impl<M: Fn() + Send + Sync> Turns for TenSeconds<'_, M> {
    fn comes(&self) -> Comes<'_> {
        if self.asked.fetch_add(1, Ordering::Relaxed) == 0 {
            self.clock.advance(Duration::from_secs(10));
            (self.meanwhile)();
        }
        Box::pin(std::future::ready(()))
    }
}

/// A look by rows that are `age` old, while others do what `meanwhile` does: what it wrote, how often it read again, and how
/// often it asked for its turn.
pub(super) fn looked_while(
    world: &World,
    age: Duration,
    meanwhile: impl Fn() + Send + Sync,
) -> (Vec<String>, usize, usize) {
    let read = || {
        PoolRows::read(&world.clouds, &world.servers, &world.activity, &world.clock, from_ref(&world.team))
    };
    let rows = block_on(read()).unwrap();
    world.clock.advance(age);
    let turns = TenSeconds { clock: &world.clock, meanwhile, asked: AtomicUsize::new(0) };
    let autoscaling = Autoscaling { turns: &turns, ..world.autoscaling() };
    let before = world.clouds.looks();
    let looked = block_on(autoscaling.tick_on(&rows, read, |_| Some(&world.cloud), &test_release())).unwrap();
    assert_eq!(looked.failed, [""; 0]);
    let wrote = looked.wrote.into_iter().map(|entry| entry.what).collect();
    (wrote, world.clouds.looks() - before, turns.asked.into_inner())
}

/// `looked_while` a person drains `made`.
fn looked(world: &World, made: &ServerId, age: Duration) -> (Vec<String>, usize, usize) {
    looked_while(world, age, || {
        let (from, to) = (Standing::Active, Standing::Draining);
        assert!(block_on(world.servers.stand(made, from, to, false)).unwrap());
    })
}

/// What another control plane's look writes in the team's log.
pub(super) fn another_wrote(world: &World, what: &str, done: bool) {
    let (team, at) = (world.team.clone(), world.clock.now());
    let (by, what, why) = (AUTOSCALER.to_owned(), what.to_owned(), "near its limit".to_owned());
    block_on(world.activity.record(Activity { team, at, by, what, why, done })).unwrap();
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

/// The cooldown was judged by the entries from before the wait, so each of two control planes added a server.
#[test]
fn a_step_another_control_plane_took_in_the_wait_is_one_to_cool_down_from() {
    for (others, adds) in [(None, true), (Some("added srv_theirs in hetzner, near its limit"), false)] {
        let world = World::new(200, "4", ScalingMode::On);
        world.waiting_build(&world.team, "prj_1");
        let (wrote, _, asked) = looked_while(&world, Duration::ZERO, || {
            others.into_iter().for_each(|what| another_wrote(&world, what, true));
        });
        assert_eq!((wrote.len(), world.machines()), (usize::from(adds), usize::from(adds)), "{wrote:?}");
        assert_eq!(asked, 2, "to act, and to read again");
    }
}

/// Each of the two wrote, and mailed, that the pool is held.
#[test]
fn a_hold_another_control_plane_wrote_in_the_wait_is_not_written_again() {
    let world = World::new(1024, "1", ScalingMode::On);
    world.confirm_an_address();
    world.made_and_called_in(512);
    world.place("prj_1", 1000);
    world.place("prj_2", 900);
    let held = "held at the limit of 1 server in hetzner: raise it with `weft clouds limit hetzner 3`";
    let (wrote, ..) = looked_while(&world, Duration::ZERO, || another_wrote(&world, held, false));
    assert_eq!((wrote, world.alerts()), (vec![], vec![]));
    // Unless nobody wrote it.
    let world_alone = World::new(1024, "1", ScalingMode::On);
    world_alone.made_and_called_in(512);
    world_alone.place("prj_1", 1000);
    world_alone.place("prj_2", 900);
    assert_eq!(looked_while(&world_alone, Duration::ZERO, || ()).0, [held]);
}
