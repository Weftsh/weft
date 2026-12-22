use std::net::{IpAddr, SocketAddr};

use weft_contracts::{CallServer, Calls, ForwardingServer, RoutingTable};
use weft_testkit::TempDir;

use super::*;

fn server(id: &str, address: [u8; 4], key: &str) -> CallServer {
    CallServer { id: id.to_owned(), address: IpAddr::from(address), router_key: format!("ed25519:{key}") }
}

fn forwarding(id: &str, address: Option<[u8; 4]>, key: Option<&str>) -> ForwardingServer {
    let router_key = key.map(|key| format!("ed25519:{key}"));
    ForwardingServer { id: id.to_owned(), address: address.map(IpAddr::from), router_key }
}

/// A router whose table is `table`.
fn router_with(table: &RoutingTable) -> (RouterState, TempDir) {
    let dir = TempDir::new("router-peers");
    std::fs::write(dir.path().join("routes.json"), serde_json::to_vec(table).unwrap()).unwrap();
    (RouterState::new(dir.path()), dir)
}

fn at(address: &str) -> SocketAddr {
    address.parse().unwrap()
}

#[test]
fn believes_by_address_only_the_forwarders_it_knows_no_key_for() {
    let table = RoutingTable {
        forwarders: vec![IpAddr::from([198, 51, 100, 1]), IpAddr::from([198, 51, 100, 2])],
        routers: vec![server("srv_new", [198, 51, 100, 1], "aa")],
        ..RoutingTable::default()
    };
    assert_eq!(
        believed_by_address(&table),
        [IpAddr::from([198, 51, 100, 2])],
        "the one from before keys alone"
    );
}

#[test]
fn knows_a_key_from_the_servers_calls_carry_too() {
    let table = RoutingTable {
        forwarders: vec![IpAddr::from([198, 51, 100, 3])],
        calls: Some(Calls {
            servers: vec![server("srv_calls", [198, 51, 100, 3], "cc")],
            ..Calls::default()
        }),
        ..RoutingTable::default()
    };
    assert_eq!(believed_by_address(&table), Vec::<IpAddr>::new());
    let keys: Vec<_> =
        listed(&table).map(|server| (server.id.as_str(), server.router_key.as_str())).collect();
    assert_eq!(keys, [("srv_calls", "ed25519:cc")]);
}

#[test]
fn takes_a_loopback_or_empty_visitor_another_server_names_for_that_server() {
    let by = at("198.51.100.1:443");
    assert_eq!(named_by(at("127.0.0.1:5000"), by), by, "its loopback is not this server's");
    assert_eq!(named_by(at("[::1]:5000"), by), by);
    assert_eq!(named_by(at("[::ffff:127.0.0.1]:5000"), by), by);
    assert_eq!(named_by(at("0.0.0.0:0"), by), by);
    assert_eq!(
        named_by(at("203.0.113.7:5000"), by),
        at("203.0.113.7:5000"),
        "a visitor is believed as named"
    );
}

/// The edge server is at 198.51.100.1; `srv_c` says it is too, and is listed there first, as a control plane might list
/// it: naming it changes nothing of who forwards here, nor of the key what comes from that address is checked against.
#[test]
fn a_server_that_says_it_is_at_a_forwarders_address_is_no_forwarder_and_its_key_vouches_for_nothing() {
    let (edge, liar) = ([198, 51, 100, 1], [198, 51, 100, 9]);
    let table = RoutingTable {
        forwarders: vec![IpAddr::from(edge)],
        forwarding: vec![forwarding("srv_edge", Some(edge), Some("ee"))],
        routers: vec![server("srv_c", edge, "cc"), server("srv_edge", edge, "ee")],
        ..RoutingTable::default()
    };
    let (router, _dir) = router_with(&table);
    assert!(forwards_here(&router, "srv_edge") && !forwards_here(&router, "srv_c"));
    assert_eq!(forwarders_keys(&router, IpAddr::from(edge)), ["ed25519:ee"]);
    assert_eq!(forwarders_keys(&router, IpAddr::from(liar)), Vec::<String>::new());
    assert_eq!(believed_by_address(&table), Vec::<IpAddr>::new());
}

#[test]
fn believes_a_forwarder_with_no_key_by_its_address_and_one_with_no_address_by_its_key() {
    let old = [198, 51, 100, 2];
    let table = RoutingTable {
        forwarders: vec![IpAddr::from(old)],
        forwarding: vec![forwarding("srv_old", Some(old), None), forwarding("srv_nat", None, Some("aa"))],
        ..RoutingTable::default()
    };
    assert_eq!(believed_by_address(&table), [IpAddr::from(old)]);
    let (router, _dir) = router_with(&table);
    assert!(forwards_here(&router, "srv_nat"), "over the channel, where it proves its key");
}

/// A router told by a control plane from before `forwarding` goes by the addresses it names, as before.
#[test]
fn reads_a_table_from_before_forwarders_were_named() {
    let table = RoutingTable {
        forwarders: vec![IpAddr::from([198, 51, 100, 1])],
        routers: vec![server("srv_edge", [198, 51, 100, 1], "ee"), server("srv_2", [198, 51, 100, 2], "bb")],
        ..RoutingTable::default()
    };
    let (router, _dir) = router_with(&table);
    assert!(forwards_here(&router, "srv_edge") && !forwards_here(&router, "srv_2"));
    assert_eq!(forwarders_keys(&router, IpAddr::from([198, 51, 100, 1])), ["ed25519:ee"]);
}
