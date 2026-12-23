use std::collections::BTreeSet;

use weft_domain::{CloudKind, ServerLabel, Spread, SpreadPhase, TeamId};

use super::*;

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

/// How many servers Weft may make in the team's cloud account.
const LIMIT: u32 = 2;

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
        arch: None,
        address: None,
        standing: Standing::Active,
        labels: labels.iter().map(|l| ServerLabel::parse(l).unwrap()).collect::<BTreeSet<_>>(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: false,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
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

/// shop's production spread to `server`, setting aside `memory_mb` there, `phase` there.
fn shop_spread(server: &str, memory_mb: u64, phase: SpreadPhase) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse("shop").unwrap(),
        server: ServerId::parse(server).unwrap(),
        memory_mb,
        phase,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    }
}

/// The pool where srv_dead, quiet a minute, holds shop and `others` are online: how much memory waits for a server
/// with shop counted as stranded there, and without.
fn waiting_mb(others: &[ServerRecord], shop_mb: u64) -> (u64, u64) {
    let mut records = vec![record("srv_dead", 4096, &["prod", "preview"], 60_000)];
    records.extend_from_slice(others);
    let stranded = [shop_on("srv_dead", shop_mb)];
    let whereabouts = Whereabouts { placements: stranded.to_vec(), ..Whereabouts::default() };
    let pool = |waiting| pool_of(LIMIT, &[], &records, &whereabouts, None, waiting, NOW).waiting_mb;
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

/// A spread holds its room and keeps its server from being destroyed until it is gone (decision 0178), even on a
/// draining server, where it still leaves.
#[test]
fn counts_a_spread_as_one_of_its_servers_apps_holding_its_room() {
    let draining = ServerRecord { standing: Standing::Draining, ..record("srv_b", 2048, &["prod"], 0) };
    let records = [record("srv_a", 2048, &["prod"], 0), draining];
    let made = [CloudServer {
        id: ServerId::parse("srv_b").unwrap(),
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        machine: weft_domain::MachineId::parse("1").ok(),
        region: "fsn1".to_owned(),
        created_at: Timestamp::from_millis(0),
        size: None,
        price: None,
    }];
    let whereabouts = Whereabouts {
        placements: vec![shop_on("srv_a", 768)],
        spreads: vec![shop_spread("srv_b", 768, SpreadPhase::Leaving)],
        ..Whereabouts::default()
    };
    let pool = pool_of(LIMIT, &made, &records, &whereabouts, None, Waiting::default(), NOW);
    let srv_b = pool.servers.iter().find(|s| s.id.as_str() == "srv_b").unwrap();
    assert_eq!((srv_b.apps, srv_b.memory_reserved_mb), (1, 768));
    let decided = weft_domain::autoscale::decide(&weft_domain::ScalingPolicy::default(), &pool, None, NOW);
    assert!(
        !matches!(decided, weft_domain::Scaling::Destroy(_)),
        "it still serves what reaches it: {decided:?}"
    );
}

/// A server takes spreads where its agent says it does and it takes productions (decision 0178), and the pool holds
/// the spreads on its servers, not one on a server that has gone quiet.
#[test]
fn a_server_takes_spreads_where_its_agent_does_and_it_takes_productions() {
    let taking = |id, labels: &[&str], ago_ms| ServerRecord {
        takes_spreads: true,
        ..record(id, 2048, labels, ago_ms)
    };
    let records = [
        taking("srv_a", &["prod"], 0),
        taking("srv_previews", &["preview"], 0),
        record("srv_old", 2048, &["prod"], 0),
        taking("srv_quiet", &["prod"], 60_000),
    ];
    let whereabouts = Whereabouts {
        placements: vec![shop_on("srv_old", 512)],
        spreads: vec![
            shop_spread("srv_a", 512, SpreadPhase::Serving),
            shop_spread("srv_quiet", 512, SpreadPhase::Serving),
        ],
        ..Whereabouts::default()
    };
    let pool = pool_of(LIMIT, &[], &records, &whereabouts, None, Waiting::default(), NOW);
    let taking: Vec<&str> = pool.servers.iter().filter(|s| s.takes_spreads).map(|s| s.id.as_str()).collect();
    assert_eq!(
        taking,
        ["srv_a"],
        "srv_previews takes no production, and srv_old's agent says nothing of spreads"
    );
    let spreads: Vec<&str> = pool.spreads.iter().map(|s| s.server.as_str()).collect();
    assert_eq!(spreads, ["srv_a"], "srv_quiet is out of the pool, and its spread with it");
}

/// An app moves only to a server its labels let take it (decision 0093): the pool says each server's, as its team set
/// them.
#[test]
fn the_pool_says_what_each_server_is_labelled_for() {
    let records = [record("srv_a", 2048, &["prod", "build"], 0), record("srv_b", 2048, &["preview"], 0)];
    let pool = pool_of(LIMIT, &[], &records, &Whereabouts::default(), None, Waiting::default(), NOW);
    let labels: Vec<_> = pool.servers.iter().map(|s| s.labels.clone()).collect();
    assert_eq!(labels, records.map(|r| r.labels));
}
