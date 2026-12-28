//! A cloud server that Weft's own look destroyed is told of in the step that forgets it (`specs/tla/ServerTold.tla`):
//! forgotten first and told of after it, a write that failed in between left nothing for the next look to find.

use weft_domain::machine_name;
use weft_ports::ProviderError;

use super::*;

impl World {
    /// The team's log takes no entries, until `log_writes`.
    pub(super) fn log_refuses(&self) {
        self.activity.refuse_for(&self.team);
    }

    pub(super) fn log_writes(&self) {
        self.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    }

    fn rows(&self) -> PoolRows {
        let (clouds, servers, activity) = (&self.clouds, &self.servers, &self.activity);
        block_on(PoolRows::read(clouds, servers, activity, &self.clock, from_ref(&self.team))).unwrap()
    }

    /// One look that goes by `rows`, read before it.
    fn look_by(&self, rows: &PoolRows) -> Result<LookedAfter, AutoscaleError> {
        let again = || async { Ok(self.rows()) };
        block_on(self.autoscaling().tick_on(rows, again, |_| Some(&self.cloud), &test_release()))
    }

    /// `server` is retired and its machine gone, and the store has it still.
    fn is_gone_and_kept(&self, server: &ServerId) {
        let kept: Vec<_> = block_on(self.clouds.servers(&self.team)).unwrap();
        assert_eq!(kept.iter().map(|row| &row.id).collect::<Vec<_>>(), [server]);
        assert_eq!((self.machines(), self.standing(server)), (0, Standing::Retired));
    }

    /// The next look says that `server` was destroyed, and why, and the one after it nothing. Its entry is the
    /// autoscaler's and of something done, which is what it rests after.
    fn tells_once(&self, server: &ServerId) {
        let before = self.entries();
        let told = self.tick().expect("the next look tells of it");
        assert_eq!(told.what, format!("destroyed {server} in hetzner"));
        assert_eq!(told.why, format!("{server} was retired: it runs no apps and takes none"));
        assert_eq!((told.by.as_str(), told.done), (AUTOSCALER, true));
        assert_eq!(block_on(self.clouds.servers(&self.team)).unwrap(), [], "forgotten with its entry");
        assert_eq!(self.tick(), None);
        assert_eq!(self.entries()[before.len()..], [told.what], "one entry");
    }
}

/// `must-fail-split`: the server the autoscaler retires and destroys in one look.
#[test]
fn a_server_the_autoscaler_destroyed_is_kept_until_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096);
    assert!(world.tick().expect("it drains it").what.starts_with("draining "));
    world.log_refuses();
    let looked = world.look(|_| Some(&world.cloud));
    assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
    world.is_gone_and_kept(&made.id);
    world.log_writes();
    world.tells_once(&made.id);
}

/// `must-fail-split`: the server retired earlier, which the upkeep destroys.
#[test]
fn a_retired_server_the_upkeep_destroyed_is_kept_until_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_retired();
    world.log_refuses();
    for _ in 0..2 {
        world.look_by(&world.rows()).unwrap_err();
        world.is_gone_and_kept(&made.id);
    }
    world.log_writes();
    world.tells_once(&made.id);
}

/// A control plane that stopped once the provider had destroyed the machine, before the store was asked for anything.
#[test]
fn a_server_destroyed_by_a_control_plane_that_stopped_is_told_of_by_the_next_look() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_retired();
    block_on(world.cloud.destroy("provider-token", made.machine.as_ref().unwrap())).unwrap();
    world.is_gone_and_kept(&made.id);
    world.tells_once(&made.id);
}

/// `must-fail-blind`: two control planes that both read the server as retired.
#[test]
fn of_two_control_planes_that_finish_a_retired_server_one_tells_and_the_other_weighs_the_pool_later() {
    let world = World::new(200, "2", ScalingMode::On);
    let made = world.made_and_retired();
    world.waiting_build(&world.team, "prj_1");
    let rows = world.rows();
    let first = world.look_by(&rows).unwrap();
    assert_eq!(first.wrote.len(), 1, "{first:?}");
    let second = world.look_by(&rows).unwrap();
    assert!(second.wrote.is_empty() && second.failed.is_empty(), "{second:?}");
    assert_eq!(world.entries(), [format!("destroyed {} in hetzner", made.id)], "one entry");
    assert_eq!(world.machines(), 0, "what it read of the pool was out of date");
    world.clock.advance(Duration::from_secs(600));
    let own = AgentReport::new("0.1.0", Some(200));
    block_on(world.servers.seen(&id("srv_own"), &world.team, &own, world.clock.now())).unwrap();
    assert!(world.tick().expect("its next look weighs it").what.starts_with("added srv_"));
}

/// The provider was never asked, so nothing is said of what it did not do.
#[test]
fn a_store_that_fails_is_never_told_of_as_a_provider_that_has_not_destroyed_a_server() {
    let world = World::new(4096, "2", ScalingMode::On);
    let retired = world.made_and_retired();
    let rows = world.rows();
    world.clouds.fail_accounts(true);
    let error = world.look_by(&rows).unwrap_err();
    assert!(matches!(error, AutoscaleError::Clouds(CloudError::Unavailable(_))), "{error:?}");
    assert_eq!(world.entries(), [""; 0]);
    world.clouds.fail_accounts(false);
    world.tells_once(&retired.id);

    // As the autoscaler retires one and destroys it in the same look.
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096);
    let drained = world.tick().expect("it drains it").what;
    let rows = world.rows();
    world.clouds.fail_accounts(true);
    let looked = world.look_by(&rows).unwrap();
    assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
    assert_eq!((world.entries(), world.standing(&made.id)), (vec![drained], Standing::Retired));
    world.clouds.fail_accounts(false);
    world.tells_once(&made.id);
}

/// What the provider says against it is for the next look's upkeep to say, and to mail.
#[test]
fn a_server_its_provider_would_not_destroy_in_the_same_look_is_told_of_as_retired() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096);
    world.tick().expect("it drains it");
    let name = machine_name(&made.id);
    world.cloud.refuse_to_destroy(&name, ProviderError::Rejected("protected".to_owned()));
    let retired = world.tick().expect("it retires it");
    assert_eq!((retired.what, retired.done), (format!("retired {}, to remove it", made.id), true));
    let refused = world.tick().expect("the upkeep says why it stands").what;
    assert!(refused.starts_with(&format!("retired {}, which hetzner refuses to destroy: ", made.id)));
    assert_eq!(world.tick(), None, "once");
    world.cloud.destroys_again(&name);
    world.tells_once(&made.id);
}

#[test]
fn a_person_who_removes_a_server_gets_no_entry_of_the_autoscalers() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let made = world.made_and_called_in(2048);
    block_on(world.autoscaling().remove(&world.cloud, &made)).unwrap();
    assert_eq!((world.machines(), world.entries()), (0, vec![]));
    assert_eq!((world.tick(), world.entries()), (None, vec![]), "nor from the next look");
}
