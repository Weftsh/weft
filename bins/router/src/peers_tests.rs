use std::net::{IpAddr, SocketAddr};

use weft_contracts::{CallServer, Calls, RoutingTable};

use super::*;

fn server(id: &str, address: [u8; 4], key: &str) -> CallServer {
    CallServer { id: id.to_owned(), address: IpAddr::from(address), router_key: format!("ed25519:{key}") }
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
