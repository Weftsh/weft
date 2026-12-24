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
    assert!(!block_on(world.moving().step(false, &world.builds())).unwrap());
    assert_eq!(world.spread_on("srv_2"), Some((SpreadPhase::Leaving, Some(first))));
    world.clock.advance(Duration::from_secs(30));
    block_on(world.moving().step(false, &world.builds())).unwrap();
    assert_eq!(world.spread_on("srv_2"), Some((SpreadPhase::Leaving, Some(first))), "the first time is kept");
}
