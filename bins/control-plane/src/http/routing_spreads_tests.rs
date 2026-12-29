//! A spread production's parts in a server's routing table (decision 0178), judged on what the stores hold.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_contracts::{HostRoute, RouteEnvironment, RouteMove};
use weft_domain::{
    AgentReport, Awake, EnvTarget, Placement, ProjectId, ServerApp, ServerId, ServerTls, Spread, TeamId,
};

use super::*;

const NOW: u64 = 1_000_000;

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

/// `server` at `198.51.100.<host>`, its agent last calling at `called`.
fn record(server: &str, host: u8, called: u64) -> ServerRecord {
    let mut report = AgentReport::new("0.3.0", Some(4096));
    report.address = Some(IpAddr::from([198, 51, 100, host]));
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

fn spread(server: &str, phase: SpreadPhase, made_at: u64) -> Spread {
    Spread {
        team: TeamId::first(),
        project: shop(),
        server: id(server),
        memory_mb: 512,
        phase,
        made_at: Timestamp::from_millis(made_at),
        left_at: None,
    }
}

/// `server` says `revisions` of shop run there, awake.
fn said(server: &str, revisions: &[&str]) -> ServerApps {
    let apps = revisions
        .iter()
        .map(|revision| ServerApp {
            project: shop(),
            revision: (*revision).to_owned(),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
            over_memory: None,
        })
        .collect();
    ServerApps { server: id(server), at: Timestamp::from_millis(NOW), apps, tls: ServerTls::default() }
}

fn route(host: &str, revision: &str, environment: RouteEnvironment) -> HostRoute {
    HostRoute {
        host: host.to_owned(),
        project: "prj_shop".to_owned(),
        revision: revision.to_owned(),
        environment,
        freeze_after_seconds: None,
        moving: None,
        spread_from: None,
        memory_mb: None,
        runs_as_production: false,
        servers: Vec::new(),
        published: Vec::new(),
    }
}

fn team() -> Vec<ServerRecord> {
    vec![record("srv_a", 1, NOW), record("srv_b", 2, NOW), record("srv_c", 3, NOW), record("srv_d", 4, NOW)]
}

fn parts_of(asking: &str, spreads: &[Spread], records: &[ServerRecord], words: &[ServerApps]) -> SpreadParts {
    let placements = [home("srv_a")];
    let homes = touched(&id(asking), &placements, spreads, &[]);
    parted(&id(asking), &homes, (spreads, &[]), records, words, Timestamp::from_millis(NOW))
}

fn named(parts: &SpreadParts) -> Vec<String> {
    let servers = parts.servers.get(&shop()).cloned().unwrap_or_default();
    servers.into_iter().map(|server| server.id).collect()
}

#[test]
fn a_spread_runs_its_production_from_its_home_and_names_the_home_first_then_each_spread_serving() {
    let spreads = [
        spread("srv_c", SpreadPhase::Serving, 2),
        spread("srv_b", SpreadPhase::Serving, 1),
        spread("srv_d", SpreadPhase::Starting, 3),
    ];
    let words = [said("srv_a", &["rev_2", "rev_1"]), said("srv_c", &["rev_1"])];
    let parts = parts_of("srv_b", &spreads, &team(), &words);
    assert!(parts.runs(&shop(), EnvTarget::Production));
    assert!(!parts.runs(&shop(), EnvTarget::Preview), "a preview never spreads");
    assert_eq!(parts.from.get(&shop()), Some(&id("srv_a")));
    assert_eq!(named(&parts), ["srv_a", "srv_c", "srv_d"], "the home first, never itself, one starting last");
    let others = &parts.servers[&shop()];
    assert_eq!(others[0].runs, ["rev_1", "rev_2"], "what the home's agent said runs there");
    assert_eq!(others[0].address, IpAddr::from([198, 51, 100, 1]));
    assert!(others[1].runs("rev_1") && !others[1].runs("rev_2"));
    assert!(others[2].runs.is_empty(), "one still starting is sent nothing");
}

#[test]
fn the_home_runs_its_own_production_and_names_its_spreads() {
    let spreads = [spread("srv_b", SpreadPhase::Serving, 1), spread("srv_c", SpreadPhase::Leaving, 2)];
    let parts = parts_of("srv_a", &spreads, &team(), &[]);
    assert!(!parts.runs(&shop(), EnvTarget::Production), "it is the placement's, not a spread's");
    assert!(parts.from.is_empty());
    assert_eq!(named(&parts), ["srv_b", "srv_c"]);
    assert!(parts.servers[&shop()][0].runs.is_empty(), "nothing said, nothing known to run");
}

/// A spread starting or leaving sends on what its own replicas cannot serve: every other server of the app names it,
/// so its router believes the visitor it names, but as running nothing, so none sends to it whatever its agent says.
#[test]
fn names_a_spread_starting_or_leaving_as_running_nothing_whatever_its_agent_says() {
    for phase in [SpreadPhase::Starting, SpreadPhase::Leaving] {
        let spreads = [spread("srv_b", SpreadPhase::Serving, 1), spread("srv_c", phase, 2)];
        let words = [said("srv_b", &["rev_1"]), said("srv_c", &["rev_1"])];
        for asking in ["srv_a", "srv_b"] {
            let parts = parts_of(asking, &spreads, &team(), &words);
            let others = &parts.servers[&shop()];
            let srv_c = others.iter().find(|server| server.id == "srv_c").expect("srv_c named");
            assert!(srv_c.runs.is_empty(), "{phase:?} on {asking}'s table: {others:?}");
        }
        let gone = [spread("srv_b", SpreadPhase::Serving, 1), spread("srv_c", SpreadPhase::None, 2)];
        assert_eq!(named(&parts_of("srv_a", &gone, &team(), &words)), ["srv_b"], "one gone is named nowhere");
    }
}

#[test]
fn a_leaving_or_starting_spread_still_runs_its_production_and_knows_where_it_is_served() {
    for phase in [SpreadPhase::Starting, SpreadPhase::Leaving] {
        let spreads = [spread("srv_b", phase, 1)];
        let parts = parts_of("srv_b", &spreads, &team(), &[]);
        assert!(parts.runs(&shop(), EnvTarget::Production), "{phase:?}");
        assert_eq!(named(&parts), ["srv_a"], "{phase:?}");
    }
}

#[test]
fn a_server_that_neither_homes_nor_spreads_a_production_has_no_part_in_it() {
    let spreads = [spread("srv_b", SpreadPhase::Serving, 1)];
    let placements = [home("srv_a")];
    assert!(touched(&id("srv_c"), &placements, &spreads, &[]).is_empty());
    assert!(touched(&id("srv_a"), &placements, &[], &[]).is_empty(), "a production with no spread has none");
}

#[test]
fn leaves_out_a_server_quiet_as_long_as_a_failover_waits_or_with_no_address() {
    let spreads = [spread("srv_b", SpreadPhase::Serving, 1), spread("srv_c", SpreadPhase::Serving, 2)];
    let quiet = NOW - weft_domain::failover::FAIL_AFTER.as_millis() as u64;
    let mut records = vec![record("srv_a", 1, quiet), record("srv_b", 2, NOW), record("srv_c", 3, NOW)];
    records[2].address = None;
    let parts = parts_of("srv_b", &spreads, &records, &[]);
    assert!(named(&parts).is_empty(), "{:?}", parts.servers);
    assert!(
        parts.runs(&shop(), EnvTarget::Production),
        "it still runs its spread, holding what it cannot serve"
    );
}

#[test]
fn marks_each_route_of_the_live_build_but_not_another_branchs_preview_and_one_forwarded_on_as_no_spreads() {
    let spreads = [spread("srv_b", SpreadPhase::Serving, 1)];
    let parts = parts_of("srv_b", &spreads, &team(), &[]);
    let mut forwarded = route("shop.example.com", "rev_live", RouteEnvironment::Production);
    forwarded.moving =
        Some(RouteMove::Forwarding { id: "mov_1".to_owned(), to: IpAddr::from([203, 0, 113, 9]) });
    let mut routes = vec![
        route("shop-1757ems0.weft.test", "rev_live", RouteEnvironment::Production),
        route("main-shop.weft-previews.test", "rev_live", RouteEnvironment::Preview),
        route("feature-shop.weft-previews.test", "rev_feature", RouteEnvironment::Preview),
        forwarded,
    ];
    parts.mark(&mut routes);
    let marked: Vec<_> = routes.iter().map(|r| r.spread_from.as_deref()).collect();
    assert_eq!(marked, [Some("srv_a"), Some("srv_a"), None, None]);
    assert_eq!(routes[1].servers.len(), 1, "the live build at its branch's name is the same process");
    assert!(routes[2].servers.is_empty());
    assert_eq!(routes[3].servers, routes[0].servers, "whose visitors it sends on still");
}
