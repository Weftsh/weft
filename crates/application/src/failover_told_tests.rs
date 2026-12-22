//! What a failover tells a team of the server it failed over (`specs/tla/ServerOffline.tla`, `FailureTold`): that it
//! went offline, as an alert mailed to the team, once, by whichever of a pass or a look tells first; and that it is
//! back once its agent calls again, however soon.

use weft_domain::{ALERT_LEASE, EmailAddress};
use weft_ports::AlertStore;

use super::*;
use crate::offline::Offline;

impl World {
    /// ops@example.com named and confirmed for the team, so that its alerts are mailed.
    fn confirm_an_address(&self) {
        let address = EmailAddress::parse("ops@example.com").unwrap();
        let (now, until) = (self.clock.now(), self.clock.now().plus(Duration::from_secs(60)));
        block_on(self.activity.add_address(&self.team, &address, "digest", now, until)).unwrap();
        assert!(block_on(self.activity.confirm("digest", now)).unwrap().is_some());
    }

    /// What each alert waiting to be mailed says.
    fn alerts(&self) -> Vec<String> {
        let claimed = block_on(self.activity.claim_alerts(self.clock.now(), ALERT_LEASE, 10)).unwrap();
        claimed.into_iter().map(|alert| alert.entry.what).collect()
    }

    /// One look at every server, as the offline loop takes it: what it told.
    fn look(&self) -> Vec<String> {
        let offline = Offline {
            servers: &self.servers,
            activity: &self.activity,
            probe: &self.routers,
            clock: &self.clock,
            rollouts: &self.rollouts,
        };
        block_on(offline.look(core::future::ready))
            .unwrap()
            .told
            .into_iter()
            .map(|told| told.entry.what)
            .collect()
    }
}

const GONE: &str = "srv_a went offline and its router was not reached: any apps it ran were started again on the \
                    team's other servers";

#[test]
fn tells_the_team_a_failed_server_went_offline_once_and_back_once_it_calls() {
    let world = two_servers();
    world.confirm_an_address();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    let passed = world.pass();
    assert_eq!(passed[0].told.as_ref().map(|t| t.what.as_str()), Some(GONE));
    assert!(world.look().is_empty(), "half a minute quiet, and told already: nothing to say");
    world.later(30, &[("srv_b", Some("198.51.100.2"))]);
    assert!(world.look().is_empty(), "a minute quiet, told by the failover: not told again");
    world.later(10, &[("srv_a", Some("203.0.113.1")), ("srv_b", Some("198.51.100.2"))]);
    assert_eq!(world.look(), ["srv_a is back online after 1 minute"]);
    assert!(world.look().is_empty(), "back once");
    // Offline was still inside the mail debounce when the server came back: nothing is mailed (decision 0196).
    assert_eq!(world.alerts(), [] as [String; 0], "recovered inside the debounce: no mails");
}

#[test]
fn tells_a_server_back_within_the_minute_back_once_it_calls() {
    let world = two_servers();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    assert!(world.pass()[0].told.is_some());
    world.later(9, &[("srv_a", Some("203.0.113.1")), ("srv_b", Some("198.51.100.2"))]);
    assert_eq!(world.look(), ["srv_a is back online after 40 s"]);
    let told = world.told();
    assert_eq!(told.len(), 4, "two apps started again, offline, then back: {told:?}");
}

#[test]
fn tells_nothing_more_of_a_server_a_look_told_offline_first() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(61, &[]);
    assert_eq!(world.pass()[0].moved.len(), 0, "nowhere to go");
    let waiting = "srv_a went offline and its router was not reached: its apps stay on it until it is back, or until \
                   another of the team's servers takes them";
    assert_eq!(world.look(), [waiting]);
    world.calls("srv_c", Some("198.51.100.3"));
    world.later(10, &[("srv_c", Some("198.51.100.3"))]);
    let passed = world.pass();
    assert_eq!(passed[0].moved.len(), 1, "srv_c takes shop");
    assert_eq!(passed[0].told, None, "the look told the team already");
    assert_eq!(world.told().iter().filter(|t| t.contains("went offline")).count(), 1);
}

#[test]
fn tells_nothing_of_a_server_whose_apps_stay_on_it_for_want_of_another() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(31, &[]);
    assert_eq!(
        world.pass()[0].told,
        None,
        "nothing moved: the look tells it at its minute, with its apps waiting"
    );
    assert!(world.told().is_empty());
}
