//! A server with a marketplace service on it, as the autoscaler sees it: one it takes nothing away from, and still one Weft
//! made.

use weft_domain::autoscale::decide;
use weft_domain::{HoldReason, MachineId, Scaling, ScalingPolicy};

use super::*;

fn made(id: &str) -> CloudServer {
    CloudServer {
        id: ServerId::parse(id).unwrap(),
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        machine: MachineId::parse("1").ok(),
        region: "fsn1".to_owned(),
        created_at: Timestamp::from_millis(0),
        size: None,
        price: None,
    }
}

fn with_service(record: ServerRecord) -> ServerRecord {
    ServerRecord { services_mb: 256, ..record }
}

#[test]
fn a_server_whose_services_hold_memory_has_services() {
    let records = [with_service(record("srv_a", 2048, &["prod"], 0)), record("srv_b", 2048, &["prod"], 0)];
    let pool = pool_with(&records, &[], &[], &[]);
    assert_eq!(pool.servers.iter().map(|s| s.has_services).collect::<Vec<_>>(), [true, false]);
}

/// Counted as one the team connected, it would leave room under the limit for one server more.
#[test]
fn at_the_limit_none_is_added_beside_a_server_with_a_service_that_weft_made() {
    let records = [record("srv_a", 2048, &["prod"], 0), with_service(record("srv_b", 2048, &["prod"], 0))];
    let jobs = new_productions(20);
    let waiting = Waiting { jobs: &jobs, ..Waiting::default() };
    let both = [made("srv_a"), made("srv_b")];
    let pool = pool_of(LIMIT, &both, &records, &Whereabouts::default(), None, waiting, NOW);
    assert!(pool.waiting_mb > 0 && pool.servers.iter().all(|s| s.removable), "{pool:?}");
    let decision = decide(&ScalingPolicy::default(), &pool, None, NOW);
    assert_eq!(decision, Scaling::Hold(HoldReason::AtMaxServers));
}
