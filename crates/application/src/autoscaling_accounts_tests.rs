//! What every cloud account of a team is owed at each look, whichever the autoscaler scales and however each is scaled
//! (`server_upkeep.rs`): each fault here left a machine, or two, billed with nobody told.

use weft_domain::{BOOT_DEADLINE, RESERVATION_SETTLES, machine_name, phase_of};
use weft_ports::ProviderError;

use super::*;

impl World {
    /// The team's own server calling in, so that the pool is as it was.
    pub(super) fn own_calls_in(&self, memory_mb: u64) {
        let report = AgentReport::new("0.1.0", Some(memory_mb));
        block_on(self.servers.seen(&id("srv_own"), &self.team, &report, self.clock.now())).unwrap();
    }

    /// A server Weft made in the account that is retired: drained, with no app on it.
    pub(super) fn made_and_retired(&self) -> CloudServer {
        let made = self.made_and_called_in(2048);
        self.retire(&made.id);
        made
    }

    fn retire(&self, server: &ServerId) {
        let (active, draining) = (Standing::Active, Standing::Draining);
        assert!(block_on(self.servers.stand(server, active, draining, false)).unwrap());
        assert!(block_on(self.servers.retire(server)).unwrap());
    }

    /// What the team's log says, oldest first.
    pub(super) fn entries(&self) -> Vec<String> {
        let mut entries = block_on(self.activity.recent(&self.team, 50)).unwrap();
        entries.reverse();
        entries.into_iter().map(|entry| entry.what).collect()
    }
}

/// Weft's own servers are looked after in every account: the one scaled was the only one ever looked at, and a machine
/// in another, or in one whose scaling is off, was billed for ever.
#[test]
fn looks_after_the_servers_of_every_account_however_each_is_scaled() {
    for (kind, mode) in [CloudKind::DigitalOcean, CloudKind::Vultr]
        .into_iter()
        .flat_map(|kind| ScalingMode::ALL.map(|mode| (kind, mode)))
    {
        let world = World::new(4096, "2", ScalingMode::On);
        let other = FakeCloud::for_token("provider-token").numbered_after(100);
        let autoscaling = world.autoscaling();
        let clouds = autoscaling.cloud();
        block_on(clouds.connect(&other, kind, "fra1", "3", "provider-token")).unwrap();
        block_on(clouds.set_scaling(kind, mode)).unwrap();
        let look = || {
            world.own_calls_in(4096);
            let looked = world.look(|asked| Some(if asked == kind { &other } else { &world.cloud }));
            assert!(looked.failed.is_empty(), "{kind:?} {mode:?}: {looked:?}");
            looked.wrote.into_iter().map(|entry| (entry.what, entry.done)).collect::<Vec<_>>()
        };
        let billed = || block_on(other.list("provider-token", "weft")).unwrap().len();
        let rows = || block_on(world.clouds.servers(&world.team)).unwrap();

        // Its answer was lost, and the provider made it all the same.
        other.lose_next_answer();
        block_on(clouds.create_server(&other, kind, &test_release(), None)).unwrap_err();
        assert_eq!(look(), vec![], "{kind:?} {mode:?}: the answer may still be on its way");
        world.clock.advance(RESERVATION_SETTLES);
        let made = rows().remove(0);
        let found = format!("found {}: {} made it, though its answer was lost", made.id, kind.as_str());
        assert_eq!(look(), [(found, true)], "{kind:?} {mode:?}");
        assert_eq!(phase_of(&rows()[0], None), weft_domain::ServerPhase::Booting, "{kind:?} {mode:?}");

        // Its agent never calls in: removed where Weft may, and said where only a person does.
        world.clock.advance(BOOT_DEADLINE);
        let (id, name) = (&made.id, kind.as_str());
        let gone = (format!("destroyed {id} in {name}"), true);
        if mode == ScalingMode::On {
            assert_eq!(look(), [(format!("gave up on {id}"), true)], "{kind:?}");
            assert_eq!(look(), [gone], "{kind:?}");
        } else {
            let said = match mode {
                ScalingMode::DryRun => format!("would give up on {id} and destroy it in {name}"),
                _ => format!("{id} never called in, and stands in {name} still"),
            };
            assert_eq!(look(), [(said, false)], "{kind:?} {mode:?}");
            assert_eq!((look(), billed()), (vec![], 1), "{kind:?} {mode:?}: once, and nothing is done");
            block_on(world.autoscaling().remove(&other, &rows()[0])).unwrap();
        }
        assert_eq!((billed(), rows()), (0, vec![]), "{kind:?} {mode:?}: nothing is billed any more");

        // A server a person retired, whose provider could not be reached just then.
        let (left, _) = block_on(clouds.create_server(&other, kind, &test_release(), None)).unwrap();
        let report = AgentReport::new("0.1.0", Some(4096));
        block_on(world.servers.seen(&left.id, &world.team, &report, world.clock.now())).unwrap();
        world.retire(&left.id);
        assert_eq!(look(), [(format!("destroyed {} in {name}", left.id), true)], "{kind:?} {mode:?}");
        assert_eq!((billed(), look()), (0, vec![]), "{kind:?} {mode:?}");
    }
}

/// A token without the right to delete, or a machine its owner protects from deletion: an answer that stays the same.
#[test]
fn a_server_its_provider_will_not_destroy_keeps_nothing_else_waiting() {
    let world = World::new(200, "4", ScalingMode::On);
    let (kept, goes) = (world.made_and_retired(), world.made_and_retired());
    world.cloud.refuse_to_destroy(&machine_name(&kept.id), ProviderError::Rejected("protected".to_owned()));
    let looked = world.look(|_| Some(&world.cloud));
    let said: Vec<&str> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
    let refused = format!("retired {}, which hetzner refuses to destroy: ", kept.id);
    assert!(said[0].starts_with(&refused) && said[0].ends_with("protected"), "{said:?}");
    assert_eq!(said[1..], [format!("destroyed {} in hetzner", goes.id)], "the second is billed no more");
    // Past the cooldown, a build that fits nowhere gets its server all the same.
    world.clock.advance(Duration::from_secs(600));
    world.own_calls_in(200);
    world.waiting_build(&TeamId::first(), "prj_1");
    let added = world.tick().expect("it adds a server");
    assert!(added.done && added.what.starts_with("added srv_"), "{added:?}");
}

#[test]
fn says_once_that_a_provider_will_not_destroy_a_server_and_mails_it() {
    let world = World::new(4096, "4", ScalingMode::On);
    world.confirm_an_address();
    let kept = world.made_and_retired();
    let name = machine_name(&kept.id);
    world.cloud.refuse_to_destroy(&name, ProviderError::Unavailable("timed out".to_owned()));
    let first = world.tick().expect("it says so");
    assert!(first.what.starts_with(&format!("retired {}, which hetzner has not destroyed yet", kept.id)));
    assert_eq!(world.alerts(), Vec::<String>::new(), "asking again may do, so nobody is woken");
    world.cloud.refuse_to_destroy(&name, ProviderError::Rejected("protected".to_owned()));
    let refused = world.tick().expect("it says what stands");
    assert!(refused.why.contains("is billed until it is gone"), "{refused:?}");
    assert_eq!(world.alerts(), [refused.what]);
    // Another entry comes between, and the provider words it another way.
    let other = Activity { what: "draining srv_x, which runs no apps, to remove it".to_owned(), ..first };
    block_on(world.activity.record(other)).unwrap();
    world.cloud.refuse_to_destroy(&name, ProviderError::Rejected("protected (request 2)".to_owned()));
    assert_eq!((world.tick(), world.tick(), world.alerts()), (None, None, vec![]));
    world.cloud.destroys_again(&name);
    assert_eq!(world.tick().unwrap().what, format!("destroyed {} in hetzner", kept.id));
    assert_eq!(world.machines(), 0, "billed no more");
}

/// What stands of a server in another account is no word on the pool: with it on top, the hold was written and mailed again.
#[test]
fn a_hold_is_said_once_whatever_is_said_of_a_server_that_never_called_in() {
    for (mode, says) in [
        (ScalingMode::DryRun, "would give up on "),
        (ScalingMode::Off, " never called in, and stands in vultr still"),
    ] {
        let world = World::new(1024, "1", ScalingMode::On);
        world.confirm_an_address();
        let other = FakeCloud::for_token("provider-token").numbered_after(100);
        let autoscaling = world.autoscaling();
        let clouds = autoscaling.cloud();
        block_on(clouds.connect(&other, CloudKind::Vultr, "fra1", "3", "provider-token")).unwrap();
        block_on(clouds.set_scaling(CloudKind::Vultr, mode)).unwrap();
        world.made_and_called_in(512);
        world.place("prj_1", 1000);
        world.place("prj_2", 900);
        block_on(clouds.create_server(&other, CloudKind::Vultr, &test_release(), None)).unwrap();
        let look = || {
            let looked =
                world.look(|kind| Some(if kind == CloudKind::Vultr { &other } else { &world.cloud }));
            assert!(looked.failed.is_empty(), "{mode:?}: {looked:?}");
            looked.wrote.into_iter().map(|entry| entry.what).collect::<Vec<_>>()
        };
        let held = look();
        assert!(held.len() == 1 && held[0].starts_with("held at the limit"), "{mode:?}: {held:?}");
        world.clock.advance(BOOT_DEADLINE);
        for server in block_on(world.servers.list(&world.team)).unwrap() {
            let report = AgentReport::new("0.1.0", server.memory_mb);
            block_on(world.servers.seen(&server.id, &world.team, &report, world.clock.now())).unwrap();
        }
        let said = look();
        assert!(said.len() == 1 && said[0].contains(says), "{mode:?}: {said:?}");
        assert_eq!(look(), [""; 0], "{mode:?}");
    }
}

/// A provider that refuses at one look and does not answer at the next wrote an entry, and mailed one, at every look.
#[test]
fn says_once_that_a_server_stands_whose_provider_answers_one_way_and_then_another() {
    let world = World::new(4096, "4", ScalingMode::On);
    world.confirm_an_address();
    let kept = world.made_and_retired();
    let name = machine_name(&kept.id);
    let look = |error: ProviderError| {
        world.cloud.refuse_to_destroy(&name, error);
        world.clock.advance(Duration::from_secs(30));
        world.own_calls_in(4096);
        (world.tick().map(|entry| entry.what), world.alerts().len())
    };
    let refused = || ProviderError::Rejected("protected".to_owned());
    let unanswered = || ProviderError::Unavailable("timed out".to_owned());
    let (first, mailed) = look(refused());
    assert!(first.is_some_and(|what| what.contains("refuses to destroy")) && mailed == 1);
    for error in [unanswered(), refused(), unanswered(), unanswered(), refused(), refused()] {
        assert_eq!(look(error), (None, 0), "it is retired, and is billed, all the while");
    }
    assert_eq!(world.entries().len(), 1);
}

/// The token of one account ran out while a server there is still to be settled.
#[test]
fn an_account_that_cannot_be_read_keeps_no_other_waiting() {
    let world = World::new(200, "2", ScalingMode::On);
    let other = FakeCloud::for_token("provider-token").numbered_after(100);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    block_on(clouds.connect(&other, CloudKind::Vultr, "fra1", "3", "provider-token")).unwrap();
    other.lose_next_answer();
    block_on(clouds.create_server(&other, CloudKind::Vultr, &test_release(), None)).unwrap_err();
    other.renew_token("another");
    world.clock.advance(RESERVATION_SETTLES);
    world.own_calls_in(200);
    world.waiting_build(&TeamId::first(), "prj_1");
    let looked = world.look(|kind| Some(if kind == CloudKind::Vultr { &other } else { &world.cloud }));
    assert!(looked.failed.len() == 1 && looked.failed[0].starts_with("vultr: "), "{looked:?}");
    assert!(looked.wrote.len() == 1 && looked.wrote[0].what.starts_with("added srv_"), "{looked:?}");
    assert_eq!(world.machines(), 1);
}

/// A dry run destroyed a server nobody asked it to, and then waited for ever for one that would never call in.
#[test]
fn a_dry_run_destroys_nothing_and_goes_on_saying_what_it_would_do() {
    let world = World::new(1024, "3", ScalingMode::DryRun);
    world.confirm_an_address();
    let autoscaling = world.autoscaling();
    let (made, _) =
        block_on(autoscaling.cloud().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap();
    assert_eq!(world.tick(), None, "booting: the autoscaler waits for it");
    world.clock.advance(BOOT_DEADLINE);
    world.own_calls_in(1024);
    let would = world.tick().expect("it says");
    assert_eq!(
        (would.what.clone(), would.done),
        (format!("would give up on {} and destroy it in hetzner", made.id), false)
    );
    assert!(would.why.contains(&format!("remove it with `weft servers destroy {}`", made.id)), "{would:?}");
    assert_eq!(world.alerts(), [would.what.as_str()], "it is billed, and only a person removes it");
    assert_eq!((world.tick(), world.machines()), (None, 1));
    world.place("prj_1", 1000);
    assert_eq!(world.tick().expect("it goes on").what, "would add a server in hetzner");
    assert_eq!((world.tick(), world.tick(), world.machines()), (None, None, 1));
    assert_eq!(world.entries(), [would.what, "would add a server in hetzner".to_owned()], "each once");
}

/// `specs/tla/ServerLifecycle.tla`, `must-fail-nodeadline`: a machine whose first boot never calls in.
#[test]
fn gives_up_on_a_server_whose_agent_never_calls_in_then_destroys_it() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    assert_eq!(world.tick(), None, "booting: the autoscaler waits for it");
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    let given_up = world.tick().expect("it acts");
    assert_eq!(given_up.what, format!("gave up on {}", made.id));
    assert!(given_up.why.contains("never called in within 15 minutes"), "{given_up:?}");
    assert_eq!(world.standing(&made.id), Standing::Retired);
    let destroyed = world.tick().expect("it acts");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
    assert_eq!(world.machines(), 0);
    assert!(
        block_on(world.clouds.servers(&world.team)).unwrap().is_empty(),
        "and nothing holds the autoscaler any more"
    );
}

/// Marked as given up on first and the entry written after it, a write that failed in between left a team to read that
/// the server was destroyed, and never why (`specs/tla/StepTold.tla`, `must-fail-split`).
#[test]
fn gives_up_on_a_server_only_once_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    world.clock.advance(BOOT_DEADLINE);
    let before = world.entries();
    world.activity.refuse_for(&world.team);
    block_on(autoscaling.tick(|_| Some(&world.cloud), &test_release())).unwrap_err();
    let records = block_on(world.servers.list(&world.team)).unwrap();
    assert!(records.iter().all(|record| record.id != made.id), "not given up on: {records:?}");
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    let given_up = world.tick().expect("the next look gives up on it");
    assert_eq!(world.standing(&made.id), Standing::Retired);
    assert_eq!(world.entries()[before.len()..], [format!("gave up on {}", made.id)], "one entry");
    assert_eq!(
        given_up.why,
        "its agent never called in within 15 minutes of its creation; it will be destroyed"
    );
    assert_eq!(world.tick().expect("it acts").what, format!("destroyed {} in hetzner", made.id));
    assert_eq!(world.machines(), 0);
}

#[test]
fn keeps_a_server_whose_agent_calls_in_however_late() {
    let world = World::new(4096, "2", ScalingMode::On);
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let (made, _) =
        block_on(clouds.create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None)).unwrap();
    world.clock.advance(weft_domain::BOOT_DEADLINE);
    block_on(world.servers.seen(
        &made.id,
        &TeamId::first(),
        &AgentReport::new("0.1.0", Some(4096)),
        world.clock.now(),
    ))
    .unwrap();
    let next = world.tick();
    assert!(next.as_ref().is_none_or(|e| !e.what.starts_with("gave up")), "{next:?}");
    assert_eq!(world.machines(), 1);
}
