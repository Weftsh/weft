//! A failover with spreads (decision 0178): a failed server's spreads are dropped, and a failed home's production goes
//! to a spread of it that serves, never to one that starts.

use weft_domain::{AccessPolicy, SpreadEvent, SpreadPhase};
use weft_ports::SpreadStore;

use super::*;

impl World {
    /// shop's production spread from its home to `to`, made serving when `serving`.
    fn spreads_to(&self, to: &str, serving: bool) {
        self.spreads("shop", to, serving);
    }

    /// As `spreads_to`, of `name`'s production.
    fn spreads(&self, name: &str, to: &str, serving: bool) {
        let project = ProjectId::parse(name).unwrap();
        let spread = Spread {
            team: self.team.clone(),
            project: project.clone(),
            server: server(to),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: self.clock.now(),
            left_at: None,
        };
        assert!(block_on(self.servers.spread(spread, failover::cutoff(self.clock.now()))).unwrap());
        if serving {
            assert!(
                block_on(self.servers.advance_spread(&project, &server(to), SpreadEvent::Serve)).unwrap()
            );
        }
    }

    fn made_private(&self, project: &str) {
        let private = AccessPolicy { private: true, ..AccessPolicy::default() };
        let project = ProjectId::parse(project).unwrap();
        assert!(block_on(weft_testkit::with_access(&self.projects, &project, &private)).unwrap());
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

/// `StepToldMC.must-fail-split.cfg`.
#[test]
fn a_failed_server_keeps_its_spreads_until_the_team_can_be_told_of_each() {
    let mut world = three_servers();
    world.runs("blog", EnvTarget::Production, "srv_a");
    world.spreads("shop", "srv_b", true);
    world.spreads("blog", "srv_b", false);
    let calling = [("srv_a", Some("203.0.113.1")), ("srv_c", Some("198.51.100.3"))];
    world.later(31, &calling);
    world.activity.refuse_for(&world.team);
    let passed = world.pass();
    assert!(passed[0].unfinished.is_some(), "the log takes no entry: {passed:?}");
    assert!(passed[0].dropped.is_empty());
    assert_eq!(world.spread_on(), ["blog on srv_b starting", "shop on srv_b serving"]);

    world.activity = MemoryActivity::default();
    world.later(10, &calling);
    let passed = world.pass();
    let dropped: Vec<&str> = passed[0].dropped.iter().map(|spread| spread.project.as_str()).collect();
    assert_eq!((dropped, &passed[0].unfinished), (vec!["blog", "shop"], &None));
    assert!(world.spread_on().is_empty());
    let why = TIMED_OUT.replace("31 s", "41 s");
    let stopped = |app: &str| {
        format!("weft: stopped serving {app}'s production from srv_b: it stopped answering ({why})")
    };
    let offline = offline_entry("srv_b", 41, "connection timed out");
    assert_eq!(world.told(), [stopped("blog"), stopped("shop"), offline]);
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
