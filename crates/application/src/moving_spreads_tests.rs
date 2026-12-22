//! Leaving spreads taken a step on by the moves loop (decision 0178): their names' leaving recorded where Weft
//! publishes none, and each gone once nothing can still send to it.

use std::time::Duration;

use weft_domain::{Spread, SpreadEvent, SpreadPhase, failover};

use super::*;

impl World {
    /// shop's production spread to `on`, then taken on by each of `events`.
    fn spread(&self, on: &str, events: &[SpreadEvent]) {
        let shop = ProjectId::parse("shop").unwrap();
        let made = Spread {
            team: self.team.clone(),
            project: shop.clone(),
            server: server(on),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: self.clock.now(),
            left_at: None,
        };
        assert!(block_on(self.servers.spread(made, failover::cutoff(self.clock.now()))).unwrap());
        for event in events {
            assert!(block_on(self.servers.advance_spread(&shop, &server(on), *event)).unwrap(), "{event:?}");
        }
    }

    /// shop's spread on `on`: its phase and when its names left it, or `None` once it is gone.
    fn spread_on(&self, on: &str) -> Option<(SpreadPhase, Option<Timestamp>)> {
        let spreads = block_on(self.servers.spreads()).unwrap();
        spreads.into_iter().find(|s| s.server.as_str() == on).map(|s| (s.phase, s.left_at))
    }

    fn names_left(&self, on: &str) {
        let shop = ProjectId::parse("shop").unwrap();
        assert!(block_on(self.servers.names_left(&shop, &server(on), self.clock.now())).unwrap());
    }
}

const LEAVING: [SpreadEvent; 2] = [SpreadEvent::Serve, SpreadEvent::End];

#[test]
fn a_leaving_spread_is_gone_once_its_names_left_it_a_window_ago_and_the_home_has_called_since() {
    let world = pool();
    world.spread("srv_2", &LEAVING);
    assert!(!world.step(), "its names have not left it yet");
    assert_eq!(world.spread_on("srv_2"), Some((SpreadPhase::Leaving, None)), "the names pass records that");
    world.names_left("srv_2");
    let left_at = world.clock.now();
    world.clock.advance(Duration::from_secs(9 * 60));
    world.connected("srv_1", 2048);
    assert!(!world.step(), "nine minutes: a router may still send to it");
    world.clock.advance(Duration::from_secs(60));
    assert!(world.step(), "ten minutes, and srv_1 has fetched a table since");
    assert_eq!(world.spread_on("srv_2"), None);
    assert_eq!(world.clock.now().since(left_at), weft_domain::LEAVE_WINDOW);
}

#[test]
fn a_leaving_spread_waits_for_every_other_server_running_the_app_to_call_in_since_its_names_left() {
    let world = pool();
    world.spread("srv_2", &LEAVING);
    world.spread("srv_3", &[SpreadEvent::Serve]);
    world.names_left("srv_2");
    world.clock.advance(Duration::from_secs(10 * 60));
    assert!(!world.step(), "neither srv_1 nor srv_3 has called since");
    world.connected("srv_1", 2048);
    assert!(!world.step(), "srv_3, serving shop too, has not called since");
    assert_eq!(world.spread_on("srv_2").map(|(phase, _)| phase), Some(SpreadPhase::Leaving));
    world.connected("srv_3", 2048);
    assert!(world.step());
    assert_eq!(world.spread_on("srv_2"), None);
    assert_eq!(world.spread_on("srv_3").map(|(phase, _)| phase), Some(SpreadPhase::Serving), "untouched");
}

#[test]
fn where_weft_publishes_no_names_the_first_look_at_a_leaving_spread_records_that_its_names_left_it() {
    let world = pool();
    world.spread("srv_2", &LEAVING);
    let first = world.clock.now();
    assert!(!block_on(world.moving().step(false)).unwrap());
    assert_eq!(world.spread_on("srv_2"), Some((SpreadPhase::Leaving, Some(first))));
    world.clock.advance(Duration::from_secs(30));
    block_on(world.moving().step(false)).unwrap();
    assert_eq!(world.spread_on("srv_2"), Some((SpreadPhase::Leaving, Some(first))), "the first time is kept");
}

#[test]
fn a_drain_says_which_apps_of_other_servers_the_server_goes_on_serving_for_a_while() {
    let world = pool();
    world.spread("srv_3", &[SpreadEvent::Serve]);
    let drained = world.drain("srv_3").unwrap();
    assert_eq!((drained.apps, drained.moving, drained.leaving), (0, None, vec!["shop".to_owned()]));
    assert_eq!(world.spread_on("srv_3").map(|(phase, _)| phase), Some(SpreadPhase::Leaving));
    let said = "octocat: draining srv_3 (it runs no app of its own; it goes on serving shop for about ten minutes, as \
                visitors move to the other servers that do)";
    assert_eq!(world.log(), [said]);
}

#[test]
fn a_drain_that_moves_an_app_says_what_leaves_the_server_besides() {
    let world = pool();
    world.spread("srv_2", &[SpreadEvent::Serve]);
    world.runs("blog", "srv_2");
    let drained = world.drain("srv_2").unwrap();
    assert_eq!((drained.apps, drained.leaving), (1, vec!["shop".to_owned()]));
    assert!(world.log()[0].contains("; it goes on serving shop for about ten minutes"), "{:?}", world.log());
}

#[test]
fn a_spread_that_served_nobody_yet_is_stopped_by_a_drain_and_not_said_to_go_on() {
    let world = pool();
    world.spread("srv_3", &[]);
    assert_eq!(world.drain("srv_3").unwrap().leaving, Vec::<String>::new());
    assert_eq!(world.spread_on("srv_3"), None);
    assert_eq!(world.log(), ["octocat: drained srv_3, which runs no apps ()"]);
}
