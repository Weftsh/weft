use std::collections::BTreeSet;

use weft_domain::{CloudKind, ScalingMode, ServerLabel, TeamId};

use super::*;

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn account() -> CloudAccount {
    CloudAccount {
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        region: "fsn1".to_owned(),
        max_servers: 2,
        scaling: ScalingMode::On,
        sealed_token: Vec::new(),
        created_at: NOW,
        price: None,
    }
}

/// A server of the team's with `memory_mb`, taking the apps `labels` name, its agent last heard `ago_ms` ago.
fn record(id: &str, memory_mb: u64, labels: &[&str], ago_ms: u64) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(NOW.as_millis() - ago_ms),
        memory_mb: Some(memory_mb),
        cpus: None,
        address: None,
        standing: Standing::Active,
        labels: labels.iter().map(|l| ServerLabel::parse(l).unwrap()).collect::<BTreeSet<_>>(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        builds_ahead: false,
        plain_processes: false,
        router_key: None,
        offline_since: None,
        bucket_away: None,
    }
}

/// shop's production, setting aside `memory_mb` on `server`.
fn shop_on(server: &str, memory_mb: u64) -> Placement {
    Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        server: ServerId::parse(server).unwrap(),
        memory_mb,
        placed_at: Timestamp::from_millis(0),
    }
}

/// The pool where srv_dead, quiet a minute, holds shop and `others` are online: how much memory waits for a server
/// with shop counted as stranded there, and without.
fn waiting_mb(others: &[ServerRecord], shop_mb: u64) -> (u64, u64) {
    let mut records = vec![record("srv_dead", 4096, &["prod", "preview"], 60_000)];
    records.extend_from_slice(others);
    let stranded = [shop_on("srv_dead", shop_mb)];
    let whereabouts = Whereabouts { placements: stranded.to_vec(), ..Whereabouts::default() };
    let pool = |waiting| pool_of(&account(), &[], &records, &whereabouts, None, waiting, NOW).waiting_mb;
    (pool(Waiting { jobs: &[], stranded: &stranded }), pool(Waiting::default()))
}

#[test]
fn counts_a_failed_servers_app_that_no_server_takes_as_waiting_for_a_server() {
    // srv_previews has room, so the pool has its warm spare, but takes no production app.
    let previews_only = record("srv_previews", 4096, &["preview"], 0);
    assert_eq!(waiting_mb(&[previews_only], 512), (512, 0));
}

#[test]
fn counts_a_stranded_app_by_the_memory_it_sets_aside() {
    let small = record("srv_small", 1024, &["prod", "preview"], 0);
    assert_eq!(waiting_mb(&[small], 2048), (2048, 0));
}

#[test]
fn counts_no_stranded_app_a_server_of_the_pool_has_room_for() {
    let roomy = record("srv_roomy", 4096, &["prod", "preview"], 0);
    assert_eq!(waiting_mb(&[roomy], 512), (0, 0), "the next failover pass starts it there");
}
