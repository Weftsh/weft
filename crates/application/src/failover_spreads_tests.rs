//! A failover with spreads (decision 0178): a failed server's spreads are dropped, and a failed home's production goes
//! to a spread of it that serves, never to one that starts.

use weft_domain::{AccessPolicy, SpreadEvent, SpreadPhase};

use super::*;

impl World {
    /// shop's production spread from its home to `to`, made serving when `serving`.
    fn spreads_to(&self, to: &str, serving: bool) {
        let spread = Spread {
            team: self.team.clone(),
            project: ProjectId::parse("shop").unwrap(),
            server: server(to),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: self.clock.now(),
            left_at: None,
        };
        assert!(block_on(self.servers.spread(spread, failover::cutoff(self.clock.now()))).unwrap());
        if serving {
            let project = ProjectId::parse("shop").unwrap();
            assert!(
                block_on(self.servers.advance_spread(&project, &server(to), SpreadEvent::Serve)).unwrap()
            );
        }
    }

    fn made_private(&self, project: &str) {
        let private = AccessPolicy { private: true, ..AccessPolicy::default() };
        let project = ProjectId::parse(project).unwrap();
        assert!(block_on(self.projects.set_access(&project, &private)).unwrap());
    }

    fn spread_on(&self) -> Vec<String> {
        let spreads = block_on(self.servers.spreads()).unwrap();
        spreads.iter().map(|s| format!("{} on {} {}", s.project, s.server, s.phase.as_str())).collect()
    }
}

const TIMED_OUT: &str =
    "its agent has not called for 31 s and its router was not reached: connection timed out";

/// srv_a reached at 203.0.113.1 running shop's production, srv_b and srv_c with room, all calling.
fn three_servers() -> World {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.calls("srv_c", Some("198.51.100.3"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world
}

#[test]
fn drops_a_failed_servers_spreads_once_and_tells_the_team() {
    let world = three_servers();
    world.spreads_to("srv_b", true);
    world.later(31, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("198.51.100.3"))]);
    let passed = world.pass();
    assert_eq!(passed.len(), 1, "a server holding a spread alone is failed over");
    let failed = &passed[0];
    assert_eq!((failed.server.as_str(), failed.moved.len(), failed.dropped.len()), ("srv_b", 0, 1));
    assert!(world.spread_on().is_empty());
    assert_eq!(world.placed(), ["shop production on srv_a"]);
    assert_eq!(*world.routers.asked.lock().unwrap(), ["http://198.51.100.2/"]);
    assert_eq!(
        world.told(),
        [
            format!("weft: stopped serving shop's production from srv_b: it stopped answering ({TIMED_OUT})"),
            offline_entry("srv_b", 31, "connection timed out"),
        ]
    );

    world.later(10, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("198.51.100.3"))]);
    assert!(world.pass().is_empty(), "srv_b holds nothing now, so it is not asked again");
    assert_eq!(world.told().len(), 2);
}

#[test]
fn a_failed_homes_production_stays_serving_on_its_spread_which_becomes_its_home() {
    let world = three_servers();
    world.spreads_to("srv_b", true);
    world.later(31, &[("srv_b", Some("198.51.100.2")), ("srv_c", Some("198.51.100.3"))]);
    let passed = world.pass();
    assert_eq!(passed[0].moved.iter().map(|(_, to)| to.as_str()).collect::<Vec<_>>(), ["srv_b"]);
    assert_eq!(world.placed(), ["shop production on srv_b"]);
    assert!(world.spread_on().is_empty(), "the spread became the home");
    assert_eq!(
        world.told(),
        [
            format!(
                "weft: kept shop's production serving on srv_b, its home now: srv_a stopped answering ({TIMED_OUT})"
            ),
            offline_entry("srv_a", 31, "connection timed out"),
        ]
    );
}

#[test]
fn a_failed_homes_production_never_goes_where_its_spread_still_starts() {
    let world = three_servers();
    world.spreads_to("srv_b", false);
    world.later(31, &[("srv_b", Some("198.51.100.2")), ("srv_c", Some("198.51.100.3"))]);
    world.pass();
    assert_eq!(world.placed(), ["shop production on srv_c"]);
    assert_eq!(world.spread_on(), ["shop on srv_b starting"]);
    assert_eq!(
        world.told(),
        [
            format!("weft: started shop's production again on srv_c: srv_a stopped answering ({TIMED_OUT})"),
            offline_entry("srv_a", 31, "connection timed out"),
        ]
    );
}

#[test]
fn a_private_production_is_not_said_to_have_been_served_by_a_spread_left_over() {
    let world = three_servers();
    world.spreads_to("srv_b", true);
    world.made_private("shop");
    world.later(31, &[("srv_b", Some("198.51.100.2")), ("srv_c", Some("198.51.100.3"))]);
    world.pass();
    assert_eq!(world.placed(), ["shop production on srv_b"]);
    let started =
        format!("weft: started shop's production again on srv_b: srv_a stopped answering ({TIMED_OUT})");
    assert_eq!(world.told()[0], started, "nothing of it ran on srv_b");
}

/// Each step of a failover is written with the entries that tell of it, or left to the next pass.
#[test]
fn what_the_team_cannot_be_told_of_waits_for_the_pass_that_can_tell_it() {
    let homes = || {
        let world = three_servers();
        world.later(31, &[("srv_b", Some("198.51.100.2")), ("srv_c", Some("198.51.100.3"))]);
        world
    };
    let spreads = || {
        let world = three_servers();
        world.spreads_to("srv_b", true);
        world.later(31, &[("srv_a", Some("203.0.113.1")), ("srv_c", Some("198.51.100.3"))]);
        world
    };
    for failed in [homes as fn() -> World, spreads] {
        let world = failed();
        let held = (world.placed(), world.spread_on());
        world.activity.refuse_for(&world.team);
        let passed = world.pass();
        assert!(passed[0].unfinished.is_some(), "{passed:?}");
        assert_eq!((passed[0].moved.len(), passed[0].dropped.len()), (0, 0));
        assert_eq!((world.placed(), world.spread_on()), held, "as it was, for the next pass");
        assert!(world.told().is_empty());

        let world = failed();
        world.pass();
        assert_ne!((world.placed(), world.spread_on()), held);
        assert_eq!(world.told().len(), 2, "what became of the app, and that its server went offline");
    }
}
