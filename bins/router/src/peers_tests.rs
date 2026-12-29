use std::net::{IpAddr, SocketAddr};

use weft_contracts::{CallServer, Calls, ForwardingServer, RoutedServices, RoutingTable};
use weft_testkit::TempDir;

use super::*;
use crate::state::tests::{once_another_has_read, while_another_reads};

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
    write(&dir, table);
    (RouterState::new(dir.path()), dir)
}

fn write(dir: &TempDir, table: &RoutingTable) {
    std::fs::write(dir.path().join("routes.json"), serde_json::to_vec(table).unwrap()).unwrap();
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

/// Also for a team with no private network, whose table lists its servers nowhere else.
#[test]
fn takes_the_channel_from_the_servers_services_run_on_or_are_called_from() {
    let services = RoutedServices {
        servers: vec![server("srv_db", [198, 51, 100, 4], "dd")],
        ..RoutedServices::default()
    };
    let table = RoutingTable { services: Some(services), ..RoutingTable::default() };
    assert_eq!(proven(&table).collect::<Vec<_>>(), [("srv_db", "ed25519:dd")]);
    let (state, _dir) = router_with(&table);
    assert!(!forwards_here(&state, "srv_db"), "it names no visitor here");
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
    assert_eq!(Sender::now(&router, IpAddr::from(edge)), Sender::Keyed(vec!["ed25519:ee".to_owned()]));
    assert_eq!(Sender::now(&router, IpAddr::from(liar)), Sender::Unlisted);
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
}

/// The three things a table can say of who sent a header, one that names `forwarding` and one from before it.
#[test]
fn tells_a_server_the_table_does_not_list_from_one_it_lists_with_no_key() {
    let [keyed, keyless, elsewhere] = [1, 2, 3].map(|last| [198, 51, 100, last]);
    let before = RoutingTable {
        forwarders: vec![IpAddr::from(keyed), IpAddr::from(keyless)],
        routers: vec![server("srv_edge", keyed, "ee"), server("srv_2", elsewhere, "bb")],
        ..RoutingTable::default()
    };
    let named = RoutingTable {
        forwarding: vec![
            forwarding("srv_edge", Some(keyed), Some("ee")),
            forwarding("srv_next", Some(keyed), Some("ff")),
            forwarding("srv_old", Some(keyless), None),
        ],
        ..before.clone()
    };
    for (table, keys) in [(before, vec!["ed25519:ee"]), (named, vec!["ed25519:ee", "ed25519:ff"])] {
        let keys = keys.into_iter().map(str::to_owned).collect();
        assert_eq!(Sender::of(&table, IpAddr::from(keyed)), Sender::Keyed(keys));
        assert_eq!(Sender::of(&table, IpAddr::from(keyless)), Sender::Keyless);
        let unlisted = Sender::of(&table, IpAddr::from(elsewhere));
        assert_eq!(unlisted, Sender::Unlisted, "one of the team's routers, and no forwarder");
    }
}

/// `TableLooks.tla`: only a server listed with a key is taken from the table a change another caller reads replaces.
#[test]
fn waits_for_the_change_another_caller_is_reading_unless_it_knows_a_key() {
    let edge = IpAddr::from([198, 51, 100, 1]);
    let listed = |key| RoutingTable {
        forwarders: vec![edge],
        forwarding: vec![forwarding("srv_edge", Some([198, 51, 100, 1]), key)],
        ..RoutingTable::default()
    };
    let keyed = Sender::Keyed(vec!["ed25519:ee".to_owned()]);
    for (before, said) in [(RoutingTable::default(), Sender::Unlisted), (listed(None), Sender::Keyless)] {
        let (router, dir) = router_with(&before);
        assert_eq!(Sender::now(&router, edge), said);
        write(&dir, &listed(Some("ee")));
        assert_eq!(once_another_has_read(&router, || Sender::now(&router, edge)), keyed);
    }
    let (router, dir) = router_with(&listed(Some("ee")));
    assert_eq!(Sender::now(&router, edge), keyed);
    write(&dir, &RoutingTable::default());
    assert_eq!(while_another_reads(&router, || Sender::now(&router, edge)), Some(keyed));
}
