//! Which of the autoscaler's entries are alerts, mailed to the team's confirmed addresses (decision 0100): a server
//! added that brings the account to its limit or one short of it, and a hold at the limit; not a dry run's words,
//! and not a server added with room to spare.

use weft_domain::{ALERT_LEASE, EmailAddress};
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
