//! A cloud server that Weft's own look added, found, freed or destroyed is told of in the step that records or forgets it
//! (`specs/tla/ServerTold.tla`): told of after it, a write that failed in between left nothing for the next look to find.

use weft_domain::{RESERVATION_SETTLES, machine_name};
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

    /// A server in `kind` whose answer was lost, its machine there if the provider `made` it.
    fn unanswered(&self, kind: CloudKind, made: bool) -> ServerId {
        self.cloud.lose_next_answer();
        let autoscaling = self.autoscaling();
        let asked = block_on(autoscaling.cloud().create_server(&self.cloud, kind, &test_release(), None));
        let Err(CloudError::Unanswered { server, .. }) = asked else { panic!("{asked:?}") };
        if !made {
            self.deleted_by_its_owner(&id(&server));
        }
        id(&server)
    }

    /// No answer can still be on its way.
    fn is_to_be_settled(&self) {
        self.clock.advance(RESERVATION_SETTLES);
        self.own_calls_in(4096);
    }

    fn deleted_by_its_owner(&self, server: &ServerId) {
        let machines = block_on(self.cloud.list("provider-token", "weft")).unwrap();
        let machine = machines.iter().find(|machine| machine.name == machine_name(server)).unwrap();
        block_on(self.cloud.destroy("provider-token", &machine.id)).unwrap();
    }

    fn reservations(&self) -> Vec<CloudServer> {
        block_on(self.clouds.servers(&self.team)).unwrap()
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

const ASKED: &str = "the cloud's answer to creating it never came, so the cloud was asked what it holds";

fn found(server: &ServerId) -> String {
    format!("found {server}: hetzner made it, though its answer was lost")
}

fn freed(server: &ServerId) -> String {
    format!("freed {server}'s place: hetzner never made it")
}

/// The log refuses the entry on the one reservation there is, which stays as it was; once the log takes entries again,
/// one says `what` became of it.
fn is_settled_once_the_log_can_say_so(world: &World, what: &str) {
    let reserved = world.reservations();
    world.log_refuses();
    for _ in 0..2 {
        let looked = world.look(|_| Some(&world.cloud));
        assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
        assert!(looked.failed[0].starts_with("hetzner: "), "{looked:?}");
        assert_eq!(world.reservations(), reserved, "as it was");
    }
    world.log_writes();
    let told = world.tick().expect("the next look settles it");
    assert_eq!((told.what.as_str(), told.why.as_str()), (what, ASKED));
    assert_eq!((told.by.as_str(), told.done), (AUTOSCALER, true));
    assert_eq!((world.tick(), world.entries()), (None, vec![told.what]), "one entry");
}

/// `must-fail-split`: recorded first, it was no reservation any more and nobody was told.
#[test]
fn a_server_found_after_a_lost_answer_stays_a_reservation_until_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let lost = world.unanswered(CloudKind::Hetzner, true);
    world.is_to_be_settled();
    is_settled_once_the_log_can_say_so(&world, &found(&lost));
    assert!(world.reservations()[0].machine.is_some(), "it is that server now");
}

/// `must-fail-split`: a place freed first left no row to tell of.
#[test]
fn the_place_of_a_server_never_made_is_kept_until_the_log_can_say_it_is_free() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let lost = world.unanswered(CloudKind::Hetzner, false);
    world.is_to_be_settled();
    is_settled_once_the_log_can_say_so(&world, &freed(&lost));
    assert_eq!(world.reservations(), []);
}

#[test]
fn two_servers_settled_in_one_look_have_an_entry_each_and_one_unwritten_hides_no_other() {
    let world = World::new(4096, "3", ScalingMode::Off);
    let lost = [world.unanswered(CloudKind::Hetzner, true), world.unanswered(CloudKind::Hetzner, false)];
    world.is_to_be_settled();
    let looked = world.look(|_| Some(&world.cloud));
    let wrote: Vec<_> = looked.wrote.iter().map(|entry| entry.what.clone()).collect();
    assert_eq!((&wrote, looked.failed.len()), (&vec![found(&lost[0]), freed(&lost[1])], 0));
    assert_eq!(world.entries(), wrote);

    let world = World::new(4096, "3", ScalingMode::Off);
    let lost = [world.unanswered(CloudKind::Hetzner, true), world.unanswered(CloudKind::Hetzner, false)];
    world.is_to_be_settled();
    world.activity.fail_word_after(1);
    let looked = world.look(|_| Some(&world.cloud));
    let wrote: Vec<_> = looked.wrote.iter().map(|entry| entry.what.clone()).collect();
    assert_eq!((wrote, looked.failed.len()), (vec![found(&lost[0])], 1), "{looked:?}");
    assert_eq!(world.tick().expect("the next look settles the second").what, freed(&lost[1]));
    assert_eq!((world.tick(), world.entries().len()), (None, 2));
}

/// `must-fail-blind`: two control planes that both read the reservation.
#[test]
fn of_two_control_planes_that_settle_a_reservation_one_tells_and_the_other_weighs_the_pool_later() {
    for made in [true, false] {
        let world = World::new(4096, "3", ScalingMode::On);
        let lost = world.unanswered(CloudKind::Hetzner, made);
        world.is_to_be_settled();
        world.place("prj_1", 4096);
        let (rows, machines) = (world.rows(), world.machines());
        let first = world.look_by(&rows).unwrap();
        assert_eq!(first.wrote.len(), 1, "{first:?}");
        let second = world.look_by(&rows).unwrap();
        assert!(second.wrote.is_empty() && second.failed.is_empty(), "{second:?}");
        assert_eq!(world.entries(), [if made { found(&lost) } else { freed(&lost) }], "one entry");
        assert_eq!(world.machines(), machines, "what it read of the pool was out of date");
    }
}

/// The other control plane saw the machine in its list and recorded it, its owner then deleted it, and this one's lists
/// have it no more: the team was told that it was found.
#[test]
fn a_server_recorded_between_a_looks_list_and_its_freeing_is_kept_and_never_called_freed() {
    let world = World::new(4096, "2", ScalingMode::Off);
    let lost = world.unanswered(CloudKind::Hetzner, true);
    world.is_to_be_settled();
    let rows = world.rows();
    world.look_by(&rows).unwrap();
    let recorded = world.reservations();
    assert!(recorded[0].machine.is_some());
    world.deleted_by_its_owner(&lost);
    let late = world.look_by(&rows).unwrap();
    assert!(late.wrote.is_empty() && late.failed.is_empty(), "{late:?}");
    assert_eq!((world.reservations(), world.entries()), (recorded, vec![found(&lost)]));
}

#[test]
fn an_account_that_cannot_be_listed_is_reported_and_keeps_no_other_waiting() {
    for (closed, open) in [(CloudKind::Hetzner, CloudKind::Vultr), (CloudKind::Vultr, CloudKind::Hetzner)] {
        let world = World::new(4096, "2", ScalingMode::Off);
        let autoscaling = world.autoscaling();
        let clouds = autoscaling.cloud();
        block_on(clouds.connect(&world.cloud, CloudKind::Vultr, "fra1", "2", "provider-token")).unwrap();
        let (_, lost) = (world.unanswered(closed, true), world.unanswered(open, true));
        world.is_to_be_settled();
        let locked_out = FakeCloud::for_token("another-token");
        let looked = world.look(|kind| Some(if kind == closed { &locked_out } else { &world.cloud }));
        let wrote: Vec<_> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
        assert_eq!(wrote, [format!("found {lost}: {} made it, though its answer was lost", open.as_str())]);
        assert!(looked.failed.len() == 1 && looked.failed[0].starts_with(closed.as_str()), "{looked:?}");
        assert!(world.tick().is_some(), "found once its provider answers");
    }
}

#[test]
fn a_person_who_removes_a_server_not_settled_yet_gets_no_entry_of_the_autoscalers() {
    for made in [true, false] {
        let world = World::new(4096, "2", ScalingMode::Off);
        world.unanswered(CloudKind::Hetzner, made);
        world.is_to_be_settled();
        block_on(world.autoscaling().remove(&world.cloud, &world.reservations()[0])).unwrap();
        assert_eq!((world.machines(), world.reservations()), (0, vec![]));
        assert_eq!((world.tick(), world.entries()), (None, vec![]), "nor from the next look");
    }
}

/// `must-fail-split`: the server was recorded first, and nobody was told why it is there. No second one is made while its
/// place is reserved, and the store's failure is never told of as the provider's.
#[test]
fn a_server_the_autoscaler_added_stays_a_reservation_until_the_log_can_say_so() {
    let world = World::new(1024, "3", ScalingMode::On);
    world.place("prj_1", 1000);
    world.log_refuses();
    let looked = world.look(|_| Some(&world.cloud));
    assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
    let reserved = world.reservations();
    assert_eq!((world.machines(), reserved.len(), &reserved[0].machine), (1, 1, &None));
    world.log_writes();
    assert_eq!((world.tick(), world.entries()), (None, vec![]), "its answer may still be on its way");
    assert_eq!((world.machines(), world.reservations()), (1, reserved.clone()));
    world.clock.advance(RESERVATION_SETTLES);
    let own = AgentReport::new("0.1.0", Some(1024));
    block_on(world.servers.seen(&id("srv_own"), &world.team, &own, world.clock.now())).unwrap();
    let told = world.tick().expect("a later look finds it");
    assert_eq!((told.what, told.why.as_str()), (found(&reserved[0].id), ASKED));
    assert_eq!(
        (world.tick(), world.entries().len(), world.machines()),
        (None, 1, 1),
        "once, and one machine"
    );
}

/// `must-fail-blind`: another control plane found the machine in the provider's list before this one recorded it.
#[test]
fn a_server_found_before_the_look_that_added_it_records_it_is_told_of_once() {
    let world = World::new(4096, "3", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (row, machine) =
        block_on(clouds.make(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    world.is_to_be_settled();
    assert_eq!(world.tick().expect("the other's look").what, found(&row.id));
    let recorded = world.reservations();
    let account = block_on(clouds.account(CloudKind::Hetzner)).unwrap().0;
    let late = block_on(autoscaling.added_telling(&account, (&row, &machine.id), 1, "apps need it")).unwrap();
    assert_eq!((late, world.entries()), (None, vec![found(&row.id)]));
    assert_eq!(world.reservations(), recorded);
}

/// None of these is a server that was added, and each is told of in words of its own.
#[test]
fn a_server_that_was_not_made_or_may_not_have_been_is_never_told_of_as_added() {
    let full = || {
        let world = World::new(1024, "1", ScalingMode::On);
        world.place("prj_1", 1000);
        world
    };
    let world = full();
    let locked_out = FakeCloud::for_token("another-token");
    let refused = world.look(|_| Some(&locked_out)).wrote.pop().expect("it says that it was refused");
    assert!(refused.what.starts_with("could not add a server in hetzner: "), "{refused:?}");
    assert_eq!((refused.done, world.reservations()), (false, vec![]), "its place is free");

    let world = full();
    world.cloud.lose_next_answer();
    let lost = world.tick().expect("it says that it had no answer");
    assert!(lost.what.starts_with("could not add a server in hetzner: "), "{lost:?}");
    assert_eq!((lost.done, world.reservations().len()), (false, 1), "its place is kept");

    let world = full();
    let rows = world.rows();
    world.made_and_called_in(1024);
    let second = world.look_by(&rows).unwrap();
    assert!(
        second.wrote.is_empty() && second.failed.is_empty(),
        "{second:?}: the limit was reached meanwhile"
    );
    assert_eq!((world.machines(), world.entries()), (1, vec![]), "and a person's server has no entry");
}
