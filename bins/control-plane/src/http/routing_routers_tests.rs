use std::collections::BTreeSet;

use weft_contracts::{EdgePass, EdgeRole, HostRoute, RouteEnvironment};
use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};

use super::*;

/// A second after every server here first called.
const NOW: Timestamp = Timestamp::from_millis(1_000);

fn server(id: &str, address: [u8; 4], key: Option<&str>) -> ServerRecord {
    let mut report = AgentReport::new("0.3.0", Some(4096));
    report.cpus = Some(2);
    report.address = Some(IpAddr::from(address));
    report.router_key = key.map(|key| format!("ed25519:{}", key.repeat(32)));
    let (id, team) = (ServerId::parse(id).unwrap(), TeamId::parse("team_a").unwrap());
    ServerRecord {
        labels: BTreeSet::new(),
        ..ServerRecord::new(id, team, &report, Timestamp::from_millis(0))
    }
}

fn moving(to: [u8; 4]) -> HostRoute {
    HostRoute {
        host: "shop-1757ems0.weft.test".to_owned(),
        project: "prj_shop".to_owned(),
        revision: "rev_1".to_owned(),
        environment: RouteEnvironment::Production,
        freeze_after_seconds: None,
        moving: Some(RouteMove::Forwarding { id: "mov_1".to_owned(), to: IpAddr::from(to) }),
        spread_from: None,
        memory_mb: None,
        runs_as_production: false,
        servers: Vec::new(),
        published: Vec::new(),
    }
}

#[test]
fn names_the_servers_forwarding_here_forwarded_to_and_passed_to_with_their_keys() {
    let records = [
        server("srv_from", [198, 51, 100, 1], Some("a1")),
        server("srv_to", [198, 51, 100, 2], Some("b2")),
        server("srv_passed", [198, 51, 100, 3], Some("c3")),
        server("srv_else", [198, 51, 100, 4], Some("d4")),
        server("srv_spread", [198, 51, 100, 5], Some("e5")),
    ];
    // The edge passes a spread production's visitors to srv_spread in turn too (decision 0178).
    let mut spread = EdgePass::to("a.weft.test", IpAddr::from([198, 51, 100, 3]));
    spread.also = vec![IpAddr::from([198, 51, 100, 5])];
    let table = RoutingTable {
        routes: vec![moving([198, 51, 100, 2])],
        forwarders: vec![IpAddr::from([198, 51, 100, 1])],
        edge: Some(EdgeRole { address: IpAddr::from([203, 0, 113, 50]), passes: vec![spread] }),
        ..RoutingTable::default()
    };
    let named: Vec<_> = routers(&table, &records, NOW).into_iter().map(|router| router.id).collect();
    assert_eq!(
        named,
        ["srv_from", "srv_passed", "srv_spread", "srv_to"],
        "never a server it trades nothing with"
    );
    let from = routers(&table, &records, NOW).into_iter().find(|router| router.id == "srv_from").unwrap();
    assert_eq!(from.router_key, format!("ed25519:{}", "a1".repeat(32)));
    assert_eq!(from.address, IpAddr::from([198, 51, 100, 1]));
}

fn named(table: &RoutingTable, records: &[ServerRecord]) -> Vec<String> {
    routers(table, records, NOW).into_iter().map(|router| router.id).collect()
}

#[test]
fn names_only_the_server_at_an_address_now_when_a_removed_server_had_it_before() {
    // A cloud hands a removed server's address to the next server it makes: the removed server's key, listed for
    // that address too, would refuse the new server's PROXY headers as forged and sign for a key nobody holds.
    let mut gone = server("srv_gone", [198, 51, 100, 1], Some("a1"));
    gone.standing = weft_domain::Standing::Retired;
    let now = server("srv_now", [198, 51, 100, 1], Some("b2"));
    let table = RoutingTable { forwarders: vec![IpAddr::from([198, 51, 100, 1])], ..RoutingTable::default() };
    assert_eq!(named(&table, &[gone, now]), ["srv_now"]);
}

/// The table of a server the edge server at 198.51.100.1, `srv_edge`, forwards to.
fn behind_the_edge() -> RoutingTable {
    RoutingTable { forwarders: vec![IpAddr::from([198, 51, 100, 1])], ..RoutingTable::default() }
}

/// `srv_a` as it is once taken over: the team's for as long as the edge server, and called in after it, its last words
/// saying it is at `address` with the key `key`.
fn taken_over(address: [u8; 4], key: &str) -> ServerRecord {
    let mut server = server("srv_a", [198, 51, 100, 9], Some("a1"));
    let (address, key) = (Some(IpAddr::from(address)), Some(format!("ed25519:{}", key.repeat(32))));
    let now = Timestamp::from_millis(900);
    server.held = weft_domain::Held::after(&server, address, key.as_ref(), now);
    (server.address, server.router_key, server.last_seen) = (address, key, now);
    server
}

/// Being heard from last was once enough: every other server was told the liar's key for the edge server's address,
/// closed the edge server's connections as forged, and believed the liar about who its visitors were.
#[test]
fn a_server_that_says_it_is_where_the_edge_server_is_or_has_its_key_changes_nothing_the_others_are_told() {
    let edge = server("srv_edge", [198, 51, 100, 1], Some("e1"));
    let calm = server("srv_a", [198, 51, 100, 9], Some("a1"));
    let ids = BTreeSet::from([edge.id.clone()]);
    let told = |records: &[ServerRecord]| {
        (routers(&behind_the_edge(), records, NOW), forwarding(&ids, records, NOW))
    };
    let before = told(&[calm, edge.clone()]);
    assert_eq!(before.0.first().map(|router| router.id.as_str()), Some("srv_edge"));
    for (address, key) in [([198, 51, 100, 1], "a1"), ([198, 51, 100, 9], "e1"), ([198, 51, 100, 1], "e1")] {
        assert_eq!(told(&[taken_over(address, key), edge.clone()]), before, "{address:?} {key}");
    }
}

#[test]
fn a_forwarder_that_says_it_is_where_another_server_is_is_named_with_its_own_key_and_no_address() {
    let there = server("srv_edge", [198, 51, 100, 1], Some("e1"));
    let named = forwarding(
        &BTreeSet::from([ServerId::parse("srv_a").unwrap()]),
        &[taken_over([198, 51, 100, 1], "a1"), there],
        NOW,
    );
    let key = Some(format!("ed25519:{}", "a1".repeat(32)));
    assert_eq!(named, [ForwardingServer { id: "srv_a".to_owned(), address: None, router_key: key }]);
}

#[test]
fn names_the_next_server_at_an_address_once_the_one_that_was_there_is_quiet() {
    let before = server("srv_before", [198, 51, 100, 1], Some("a1"));
    let mut after = server("srv_now", [198, 51, 100, 1], Some("b2"));
    let hour = Timestamp::from_millis(3_600_000);
    after.held.address = after.address.map(|address| (address, hour));
    after.last_seen = hour;
    let at = |now| -> Vec<String> {
        let named = routers(&behind_the_edge(), &[before.clone(), after.clone()], now);
        named.into_iter().map(|router| router.id).collect()
    };
    assert_eq!(at(NOW), ["srv_before"], "whichever called last");
    assert_eq!(at(hour), ["srv_now"], "a destroyed server's address goes to the next the cloud makes");
}

#[test]
fn leaves_out_a_server_whose_agent_has_said_no_key_so_it_is_believed_as_before() {
    let records = [server("srv_old", [198, 51, 100, 1], None)];
    let table = RoutingTable { forwarders: vec![IpAddr::from([198, 51, 100, 1])], ..RoutingTable::default() };
    assert_eq!(routers(&table, &records, NOW), Vec::new());
}

#[test]
fn names_every_other_server_serving_a_production_it_runs() {
    let records = [
        server("srv_home", [198, 51, 100, 1], Some("a1")),
        server("srv_else", [198, 51, 100, 4], Some("d4")),
    ];
    let mut route = moving([198, 51, 100, 9]);
    route.moving = None;
    route.servers = vec![weft_contracts::RouteServer {
        id: "srv_home".to_owned(),
        address: IpAddr::from([198, 51, 100, 1]),
        runs: vec!["rev_1".to_owned()],
    }];
    let table = RoutingTable { routes: vec![route], ..RoutingTable::default() };
    let named: Vec<_> = routers(&table, &records, NOW).into_iter().map(|router| router.id).collect();
    assert_eq!(named, ["srv_home"], "the home its router sends on to, with its key");
}

#[test]
fn names_a_private_projects_move_target_too() {
    let records = [server("srv_to", [198, 51, 100, 2], Some("b2"))];
    let table = RoutingTable { private: vec![moving([198, 51, 100, 2])], ..RoutingTable::default() };
    assert_eq!(routers(&table, &records, NOW).len(), 1);
}
