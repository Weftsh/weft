use std::time::Duration;

use super::*;
use crate::ids::{ProjectId, ServerId};
use crate::time::Timestamp;

fn at(secs: u64) -> Timestamp {
    Timestamp::from_millis(secs * 1000)
}

fn srv(n: &str) -> ServerId {
    ServerId::parse(n).unwrap()
}

#[test]
fn offline_alert_waits_four_minutes_from_the_last_call() {
    assert_eq!(offline_alert_due(at(10)), at(10).plus(OFFLINE_ALERT_AFTER));
    assert_eq!(OFFLINE_ALERT_AFTER, Duration::from_secs(240));
}

#[test]
fn planned_maintenance_holds_for_three_minutes() {
    assert!(in_planned_maintenance(at(0), at(179)));
    assert!(!in_planned_maintenance(at(0), at(180)));
}

#[test]
fn flap_cooldown_blocks_repeats_for_twenty_minutes() {
    assert!(flap_allows(None, at(0)));
    assert!(!flap_allows(Some(at(0)), at(19 * 60)));
    assert!(flap_allows(Some(at(0)), at(20 * 60)));
}

#[test]
fn acme_tls_grace_is_three_minutes_from_live() {
    assert!(in_acme_tls_grace(at(0), at(179)));
    assert!(!in_acme_tls_grace(at(0), at(180)));
}

#[test]
fn recognises_tls_issuance_failures_and_not_plain_refused() {
    assert!(is_tls_issuance_failure("HTTPS at 203.0.113.1 has no certificate for shop.weft.test yet"));
    assert!(is_tls_issuance_failure("tls handshake eof"));
    assert!(is_tls_issuance_failure("error:0A000086:SSL routines::certificate verify failed"));
    assert!(!is_tls_issuance_failure("connection refused"));
    assert!(!is_tls_issuance_failure("no answer within 10 seconds"));
}

#[test]
fn coalesces_offline_with_edge_standby_loss_into_one_incident() {
    let (what, why) = coalesce_offline(
        "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back",
        "its agent has not called for 4 minutes",
        Some((
            "nothing stands by for the edge address 203.0.113.50".to_owned(),
            "srv_1 went offline".to_owned(),
        )),
    );
    assert!(what.contains("srv_1 went offline"));
    assert!(what.contains("nothing stands by for the edge address"));
    assert!(why.contains("4 minutes"));
    assert!(why.contains("srv_1 went offline"));
}

#[test]
fn coalesces_recovery_with_edge_standby_restored() {
    let (what, why) = coalesce_recovery(
        "srv_1 is back online after 5 minutes",
        "its agent is calling again",
        Some((
            "srv_2 stands by for the edge address 203.0.113.50".to_owned(),
            "srv_1 left the edge".to_owned(),
        )),
    );
    assert!(what.contains("is back online"));
    assert!(what.contains("stands by for the edge"));
    assert!(why.contains("calling again"));
}

#[test]
fn connection_incident_helpers_name_the_server() {
    let offline =
        "srv_a went offline: its apps keep serving as they were, and deploys to it wait until it is back";
    assert!(is_connection_incident(offline));
    assert_eq!(incident_server(offline), Some(srv("srv_a")));
    assert!(is_connection_incident("srv_a is back online after 2 minutes"));
    assert!(!is_connection_incident("shop's production is down: 502 from https://shop.weft.test/"));
    assert_eq!(server_incident_key(&srv("srv_1")), "server:srv_1");
    assert_eq!(offline_alert_prefix(&srv("srv_1")), "srv_1 went offline");
}

#[test]
fn uptime_incident_helpers_name_the_project() {
    let down = "shop's production is down [prj_a]: 502 from https://shop.weft.test/";
    assert!(is_uptime_incident(down));
    assert_eq!(incident_project(down), Some(ProjectId::parse("prj_a").unwrap()));
    assert_eq!(uptime_incident_key(&ProjectId::parse("prj_a").unwrap()), "uptime:prj_a");
    assert!(is_burst_digest("further alerts held (rate limit)"));
}
