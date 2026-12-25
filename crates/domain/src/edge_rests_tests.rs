//! When an edge's record says that its address rests at the holder (the model's `RestsWhereRead`).

use super::*;

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

fn record(holder: Option<&str>, routes: &[&str], read_at: Option<&str>) -> EdgeRecord {
    EdgeRecord {
        team: TeamId::first(),
        cloud: CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "203.0.113.50".parse().unwrap(),
        region: Some("fsn1".into()),
        holder: holder.map(id),
        standby: Some(id("srv_c")),
        routes: routes.iter().map(|server| id(server)).collect(),
        read_at: read_at.map(id),
        revision: 1,
        since: Timestamp::from_millis(0),
        ending: None,
        names_left: None,
    }
}

#[test]
fn an_address_rests_at_the_holder_once_it_was_read_there_and_may_be_routed_nowhere_else() {
    let (a, b) = (Some("srv_a"), Some("srv_b"));
    assert_eq!(record(a, &["srv_a"], a).rests_at(), Some(&id("srv_a")));
    for (edge, why) in [
        (record(a, &["srv_a"], None), "nothing was read, as when edge mode was just turned on"),
        (record(b, &["srv_a"], a), "another holder was chosen since"),
        (record(b, &["srv_b"], a), "a control plane of the release before read it at the new one"),
        (record(a, &["srv_a", "srv_b"], a), "and one asked for a move since it was read"),
        (record(a, &["srv_b"], a), "or read it elsewhere"),
        (record(a, &[], a), "nothing says where it may be routed"),
        (record(None, &["srv_a"], a), "no server is to have it"),
        (record(None, &[], None), "nothing is known"),
    ] {
        assert_eq!(edge.rests_at(), None, "{why}");
    }
}
