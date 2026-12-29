//! Which teams the autoscaler's loop looks at (decision 0178).

use std::collections::BTreeSet;

use weft_domain::{ProjectId, ServerId, ServerLabel, SpreadPhase};

use super::*;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// `team`'s server `id`, its agent taking spreads where `takes_spreads` says.
fn server(team_id: &str, id: &str, takes_spreads: bool) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: team(team_id),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(0),
        memory_mb: Some(4096),
        cpus: Some(2),
        arch: None,
        address: None,
        held: weft_domain::Held::default(),
        standing: Standing::Active,
        labels: ServerLabel::every(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads,
        takes_memory: false,
        runs_services: false,
        services_mb: 0,
        router_key: None,
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

#[test]
fn looks_at_each_cloud_team_and_each_other_team_that_may_spread_a_production() {
    let retired = ServerRecord { standing: Standing::Retired, ..server("team_retired", "srv_r2", true) };
    let fleet = [
        server("team_cloud", "srv_c1", false),
        server("team_two", "srv_t1", true),
        server("team_two", "srv_t2", false),
        server("team_old", "srv_o1", false),
        server("team_old", "srv_o2", false),
        server("team_one", "srv_n1", true),
        server("team_retired", "srv_r1", true),
        retired,
    ];
    let spread = Spread {
        team: team("team_ending"),
        project: ProjectId::parse("shop").unwrap(),
        server: ServerId::parse("srv_e2").unwrap(),
        memory_mb: 512,
        phase: SpreadPhase::Serving,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    };
    let looked = looked_at(vec![team("team_cloud"), team("team_two")], &fleet, &[spread]);
    let looked: BTreeSet<(String, bool)> =
        looked.into_iter().map(|(t, cloud)| (t.to_string(), cloud)).collect();
    let expected = [("team_cloud", true), ("team_two", true), ("team_ending", false)];
    let expected: BTreeSet<(String, bool)> = expected.into_iter().map(|(t, c)| (t.to_owned(), c)).collect();
    // team_old's agents say nothing of spreads, team_one has one server, and team_retired one still in the pool.
    assert_eq!(looked, expected, "each once, a cloud team as one");
}
