//! Rows a pass read a while ago (decision 1240): how old they may be when a look goes by them, asked as it begins and
//! again before it weighs the pool.

use std::slice::from_ref;
use std::sync::Arc;

use weft_domain::machine_name;
use weft_ports::ProviderError;

use super::*;
use crate::autoscale_reads::{OLD_AFTER, PoolRows};

/// Just short of `OLD_AFTER`.
const FRESH: Duration = Duration::from_millis(4_999);

/// A person drains `server`.
fn drained(servers: &MemoryServers, server: &ServerId) {
    assert!(block_on(servers.stand(server, Standing::Active, Standing::Draining, false)).unwrap());
}

impl World {
    /// What a pass reads now, this team's part.
    fn read(&self) -> PoolRows {
        let teams = [TeamId::parse("team_other").unwrap(), self.team.clone()];
        block_on(self.read_at(&self.clock, &teams)).unwrap().of(&self.team)
    }

    async fn read_at(&self, clock: &ManualClock, teams: &[TeamId]) -> Result<PoolRows, AutoscaleError> {
        PoolRows::read(&self.clouds, &self.servers, &self.activity, clock, teams).await
    }
}

/// The pool holds more than it needs: a look that knows the server for a drained one destroys it, and one that takes it
/// for active has its drain refused by the store, and says nothing.
#[test]
fn a_look_goes_by_the_rows_it_is_handed_until_they_are_five_seconds_old() {
    assert_eq!(OLD_AFTER, Duration::from_secs(5));
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(4096, "2", ScalingMode::On);
        let made = world.made_and_called_in(4096);
        let rows = world.read();
        drained(&world.servers, &made.id);
        world.clock.advance(passed);
        // The read of the team's edge as the server is destroyed is none of its servers.
        let before = world.clouds.looks();
        let again = || world.read_at(&world.clock, from_ref(&world.team));
        let looked =
            block_on(world.autoscaling().tick_on(rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        let said: Vec<&str> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
        let destroyed = format!("destroyed {} in hetzner", made.id);
        let expected: &[&str] = if read_again { &[&destroyed] } else { &[] };
        assert_eq!((said.as_slice(), looked.failed.len()), (expected, 0), "after {passed:?}");
        assert_eq!(world.clouds.looks() - before, usize::from(read_again), "after {passed:?}");
    }
}

/// A clock set back since says nothing of how old the rows are.
#[test]
fn rows_from_after_now_are_read_again() {
    let world = World::new(4096, "2", ScalingMode::On);
    let rows = world.read();
    let earlier = ManualClock::at(world.clock.now().as_millis() - 1);
    let before = world.clouds.looks();
    block_on(rows.fresh(&earlier, || world.read_at(&earlier, from_ref(&world.team)))).unwrap();
    assert_eq!(world.clouds.looks() - before, 1);
}

/// The upkeep asks a cloud to destroy a retired server, which takes `passed` and is refused, so it changed nothing and the
/// pool is weighed: by then a person has drained another server.
#[test]
fn the_pool_is_weighed_by_rows_read_again_where_the_upkeep_took_five_seconds() {
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(4096, "4", ScalingMode::On);
        let (kept, made) = (world.made_and_called_in(4096), world.made_and_called_in(4096));
        drained(&world.servers, &kept.id);
        assert!(block_on(world.servers.retire(&kept.id)).unwrap());
        let busy = ProviderError::Unavailable("timed out".to_owned());
        world.cloud.refuse_to_destroy(&machine_name(&kept.id), busy);
        let clock = Arc::new(ManualClock::at(world.clock.now().as_millis()));
        let rows = world.read();
        // The next read is of the team's edge, just before the cloud is asked: its answer comes `passed` later.
        let (later, id) = (Arc::clone(&clock), made.id.clone());
        world.servers.after_the_next_look(move |servers| {
            later.advance(passed);
            drained(servers, &id);
        });
        let autoscaling = Autoscaling { clock: &*clock, ..world.autoscaling() };
        let again = || world.read_at(&clock, from_ref(&world.team));
        let looked =
            block_on(autoscaling.tick_on(rows, again, |_| Some(&world.cloud), &test_release())).unwrap();
        assert_eq!(looked.failed, [""; 0], "after {passed:?}");
        assert!(looked.wrote[0].what.starts_with(&format!("retired {}, which", kept.id)), "{looked:?}");
        let rest: Vec<&str> = looked.wrote[1..].iter().map(|entry| entry.what.as_str()).collect();
        let destroyed = format!("destroyed {} in hetzner", made.id);
        let expected: &[&str] = if read_again { &[&destroyed] } else { &[] };
        assert_eq!(rest, expected, "after {passed:?}");
    }
}

/// They hold every looked-at team's sealed tokens, which no line of a log may.
#[test]
fn rows_never_print_what_they_hold() {
    let world = World::new(4096, "2", ScalingMode::On);
    let rows = world.read();
    let [account] = rows.accounts.as_slice() else { panic!("one account") };
    let (token, said) = (format!("{:?}", account.sealed_token), format!("{rows:?}"));
    assert!(!account.sealed_token.is_empty() && !said.contains(&token), "{said}");
    assert_eq!(said, format!("PoolRows {{ read_at: {:?}, .. }}", world.clock.now()));
}
