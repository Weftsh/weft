//! Which of the autoscaler's entries are alerts, mailed to the team's confirmed addresses (decision 0100): a server
//! added that brings the account to its limit or one short of it, and a hold at the limit; not a dry run's words,
//! and not a server added with room to spare.

use weft_domain::{ALERT_LEASE, EmailAddress, alert_mail};
use weft_ports::AlertStore;

use super::*;

impl World {
    /// ops@example.com named and confirmed for the team.
    pub(super) fn confirm_an_address(&self) {
        let address = EmailAddress::parse("ops@example.com").unwrap();
        let (now, until) = (self.clock.now(), self.clock.now().plus(Duration::from_secs(60)));
        block_on(self.activity.add_address(&self.team, &address, "digest", now, until)).unwrap();
        assert!(block_on(self.activity.confirm("digest", now)).unwrap().is_some());
    }

    /// What each alert in the outbox says.
    pub(super) fn alerts(&self) -> Vec<String> {
        let claimed = block_on(self.activity.claim_alerts(self.clock.now(), ALERT_LEASE, 10)).unwrap();
        claimed.into_iter().map(|alert| alert.entry.what).collect()
    }
}

#[test]
fn a_server_added_up_to_the_limit_is_an_alert() {
    let world = World::new(1024, "1", ScalingMode::On);
    world.confirm_an_address();
    world.place("prj_1", 1000);
    let added = world.tick().expect("it adds a server");
    assert!(added.done, "{}", added.what);
    assert_eq!(world.alerts(), [added.what]);
}

#[test]
fn a_server_added_one_short_of_the_limit_is_an_alert() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.confirm_an_address();
    world.place("prj_1", 1000);
    let added = world.tick().expect("it adds a server");
    assert_eq!(world.alerts(), [added.what]);
}

#[test]
fn a_server_added_with_room_to_spare_is_only_in_the_log() {
    let world = World::new(1024, "5", ScalingMode::On);
    world.confirm_an_address();
    world.place("prj_1", 1000);
    assert!(world.tick().expect("it adds a server").done);
    assert_eq!(world.alerts(), Vec::<String>::new());
}

#[test]
fn a_dry_runs_words_are_only_in_the_log() {
    let world = World::new(1024, "1", ScalingMode::DryRun);
    world.confirm_an_address();
    world.place("prj_1", 1000);
    assert!(!world.tick().expect("it says what it would do").done);
    assert_eq!(world.alerts(), Vec::<String>::new());
}

/// One of the two servers Weft made has gone quiet, and is no part of the pool; with a server the team connected beside
/// the other, and with none that calls in. The limit is the account's all the same (issue #1857).
#[test]
fn a_hold_names_one_limit_in_the_log_and_in_the_mail() {
    for with_their_own in [true, false] {
        let world = World::new(256, "2", ScalingMode::On);
        world.confirm_an_address();
        world.made_and_called_in(256);
        let calls = world.made_and_called_in(256).id.to_string();
        world.clock.advance(Duration::from_secs(600));
        world.calling(&calls, 256);
        if with_their_own {
            world.calling("srv_own", 256);
        }
        let held = world.tick().expect("it says that it holds");
        assert!(held.what.starts_with("held at the limit of 2 servers in hetzner"), "{held:?}");
        assert!(held.why.contains("; at the limit of 2 servers"), "own: {with_their_own}, {held:?}");
        assert_eq!(held.why.matches("the limit of").count(), 1, "{held:?}");
        let mailed = block_on(world.activity.claim_alerts(world.clock.now(), ALERT_LEASE, 10)).unwrap();
        let to = EmailAddress::parse("ops@example.com").unwrap();
        let mails: Vec<_> =
            mailed.iter().map(|alert| alert_mail(&alert.entry, &to, "https://cp.test").text).collect();
        assert!(mails.len() == 1 && mails[0].contains(&held.why), "{mails:?}");
    }
}
