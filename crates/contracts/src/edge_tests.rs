use serde_json::json;

use super::*;
use crate::RoutingTable;

/// A routing table as a control plane that says nothing of where the edge address is sends it.
const BEFORE: &str = r#"{"routes":[{"host":"shop.weft.app","project":"prj_1","revision":"rev_1","environment":"production"}],"edge":{"address":"203.0.113.50"},"addresses":["198.51.100.7","203.0.113.50"]}"#;

/// Every server's table can say where the edge address is (decision 0210). A table without it is read, and written, as
/// it was before.
#[test]
fn a_table_that_does_not_say_where_the_edge_address_is_is_the_one_of_before() {
    let table: RoutingTable = serde_json::from_str(BEFORE).unwrap();
    assert_eq!(table.edge_at, None);
    assert_eq!(table.routes.len(), 1);
    assert_eq!(serde_json::to_string(&table).unwrap(), BEFORE, "byte for byte");
}

#[test]
fn a_table_says_which_server_the_edge_address_is_at_or_that_it_is_being_moved() {
    let address = "203.0.113.50".parse().unwrap();
    for (sent, server) in [
        (json!({ "address": "203.0.113.50", "server": "srv_a" }), Some("srv_a".to_owned())),
        (json!({ "address": "203.0.113.50" }), None),
    ] {
        let mut table: serde_json::Value = serde_json::from_str(BEFORE).unwrap();
        table["edge_at"] = sent;
        let read: RoutingTable = serde_json::from_value(table.clone()).unwrap();
        assert_eq!(read.edge_at, Some(EdgeAt { address, server }));
        assert_eq!(serde_json::to_value(&read).unwrap(), table);
    }
}

/// An agent and a router from before the field read past it: a name none of them knows is put in its place here.
#[test]
fn a_reader_that_does_not_know_where_the_edge_address_is_reads_the_rest_of_the_table() {
    let mut table: serde_json::Value = serde_json::from_str(BEFORE).unwrap();
    table["edge_at_of_a_later_release"] = json!({ "address": "203.0.113.50", "server": "srv_a" });
    let read: RoutingTable = serde_json::from_value(table).unwrap();
    assert_eq!(read, serde_json::from_str(BEFORE).unwrap());
}
