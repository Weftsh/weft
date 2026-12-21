//! An edge server's turns for a spread production (decision 0178), judged on what the stores hold.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_domain::{AgentReport, SpreadPhase, TeamId};

use super::*;

const NOW: u64 = 10_000_000;

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn at(host: u8) -> IpAddr {
    IpAddr::from([198, 51, 100, host])
}

/// `server` at `198.51.100.<host>`, its agent taking spreads and last calling at `called`.
fn record(server: &str, host: u8, called: u64) -> ServerRecord {
    let mut report = AgentReport::new("0.3.0", Some(4096));
    report.address = Some(at(host));
    report.takes_spreads = true;
    ServerRecord {
        labels: BTreeSet::new(),
        ..ServerRecord::new(id(server), TeamId::first(), &report, Timestamp::from_millis(called))
    }
}

fn home(server: &str) -> Placement {
    Placement {
        project: shop(),
        environment: EnvTarget::Production,
        server: id(server),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(0),
    }
}

fn spread(server: &str, phase: SpreadPhase) -> Spread {
    Spread {
        team: TeamId::first(),
        project: shop(),
        server: id(server),
        memory_mb: 512,
        phase,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    }
}

/// The edge server `asking`'s turns for shop, its home on srv_home and spreads on srv_two (serving) and srv_new
/// (starting), with `records` the team's servers.
fn serving(asking: &str, records: &[ServerRecord]) -> Serving {
    let spreads = [spread("srv_two", SpreadPhase::Serving), spread("srv_new", SpreadPhase::Starting)];
    Serving::of(&id(asking), records, &[home("srv_home")], &spreads, Timestamp::from_millis(NOW))
}

fn team() -> Vec<ServerRecord> {
    vec![
        record("srv_home", 1, NOW),
        record("srv_two", 2, NOW),
        record("srv_new", 3, NOW),
        record("srv_edge", 9, NOW),
    ]
}

#[test]
fn an_edge_server_that_runs_none_of_it_passes_its_hosts_to_the_home_and_each_serving_spread_in_turn() {
    let pass =
        serving("srv_edge", &team()).pass(&id("srv_edge"), "shop-1757ems0.weft.test", &shop()).unwrap();
    assert_eq!((pass.to, pass.also.as_slice(), pass.here), (at(1), [at(2)].as_slice(), false));
    assert_eq!(pass.host, "shop-1757ems0.weft.test");
}

#[test]
fn an_edge_server_that_serves_it_takes_its_own_turn_beside_the_others() {
    let from_home =
        serving("srv_home", &team()).pass(&id("srv_home"), "shop-1757ems0.weft.test", &shop()).unwrap();
    assert_eq!((from_home.to, from_home.also, from_home.here), (at(2), Vec::new(), true));
    let from_spread =
        serving("srv_two", &team()).pass(&id("srv_two"), "shop-1757ems0.weft.test", &shop()).unwrap();
    assert_eq!((from_spread.to, from_spread.here), (at(1), true), "the home first, then itself");
}

#[test]
fn a_starting_spread_takes_no_turn_and_one_running_it_passes_every_visitor_on() {
    let pass = serving("srv_new", &team()).pass(&id("srv_new"), "shop-1757ems0.weft.test", &shop()).unwrap();
    assert_eq!((pass.to, pass.also.as_slice(), pass.here), (at(1), [at(2)].as_slice(), false));
}

#[test]
fn a_server_quiet_as_long_as_a_failover_waits_takes_no_turn() {
    let mut records = team();
    records[1] = record("srv_two", 2, 0);
    let from_home = serving("srv_home", &records).pass(&id("srv_home"), "shop-1757ems0.weft.test", &shop());
    assert_eq!(from_home, None, "the home alone serves it: answered here");
    let from_edge =
        serving("srv_edge", &records).pass(&id("srv_edge"), "shop-1757ems0.weft.test", &shop()).unwrap();
    assert_eq!((from_edge.to, from_edge.also, from_edge.here), (at(1), Vec::new(), false));
}

#[test]
fn an_edge_server_whose_agent_takes_no_spreads_is_given_no_turns() {
    let mut records = team();
    records[3] = ServerRecord { takes_spreads: false, ..records[3].clone() };
    assert_eq!(serving("srv_edge", &records).pass(&id("srv_edge"), "shop-1757ems0.weft.test", &shop()), None);
}

#[test]
fn a_production_on_its_home_alone_is_given_no_turns() {
    let alone = Serving::of(
        &id("srv_edge"),
        &team(),
        &[home("srv_home")],
        &[spread("srv_two", SpreadPhase::Leaving)],
        Timestamp::from_millis(NOW),
    );
    assert_eq!(alone.pass(&id("srv_edge"), "shop-1757ems0.weft.test", &shop()), None);
}

#[test]
fn an_edge_server_whose_spread_starts_or_leaves_passes_every_visitor_to_the_home_alone_serving_it() {
    for phase in [SpreadPhase::Starting, SpreadPhase::Leaving] {
        let spreads = [spread("srv_two", phase)];
        let now = Timestamp::from_millis(NOW);
        let alone = Serving::of(&id("srv_two"), &team(), &[home("srv_home")], &spreads, now);
        let pass = alone.pass(&id("srv_two"), "shop-1757ems0.weft.test", &shop());
        let pass = pass.map(|pass| (pass.to, pass.also, pass.here));
        assert_eq!(
            pass,
            Some((at(1), Vec::new(), false)),
            "a spread {phase:?} is sent nothing, as names send it nothing"
        );
    }
}
