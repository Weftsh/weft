//! Which teams the moves loop takes a turn for.

use weft_domain::{EnvTarget, MoveCause, MoveId, MovePhase, ProjectId, ServerId, ServerLabel, SpreadPhase};

use super::*;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn server(team_id: &str, id: &str, standing: Standing) -> ServerRecord {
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
        standing,
        labels: ServerLabel::every(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: true,
        takes_memory: false,
        router_key: None,
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

fn moving(team_id: &str, phase: MovePhase) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: team(team_id),
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        from: ServerId::parse("srv_1").unwrap(),
        to: ServerId::parse("srv_2").unwrap(),
        memory_mb: 512,
        phase,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    }
}

fn spread(team_id: &str, phase: SpreadPhase) -> Spread {
    Spread {
        team: team(team_id),
        project: ProjectId::parse("shop").unwrap(),
        server: ServerId::parse("srv_2").unwrap(),
        memory_mb: 512,
        phase,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    }
}

#[test]
fn takes_a_turn_for_each_team_moving_draining_or_with_a_spread() {
    let moves = [moving("team_moving", MovePhase::Booked), moving("team_moved", MovePhase::Done)];
    let fleet = [
        server("team_draining", "srv_d", Standing::Draining),
        server("team_still", "srv_s", Standing::Active),
    ];
    let spreads =
        [spread("team_leaving", SpreadPhase::Leaving), spread("team_serving", SpreadPhase::Serving)];
    let teams: Vec<String> = moving_teams(&moves, &fleet, &spreads).iter().map(ToString::to_string).collect();
    assert_eq!(teams, ["team_draining", "team_leaving", "team_moving", "team_serving"]);
}

/// After an outage of every control plane, every agent has been quiet: none has failed for that (`failover`).
#[test]
fn a_control_planes_first_minute_leads_no_move_for_a_silence() {
    let started = Timestamp::from_millis(5_000_000);
    let after = |wait: Duration| led_by(started, started.plus(wait));
    assert_eq!(after(Duration::ZERO), LedBy::Certificates);
    assert_eq!(after(failover::FAILOVER_GRACE - Duration::from_millis(1)), LedBy::Certificates);
    assert_eq!(after(failover::FAILOVER_GRACE), LedBy::Anything);
}
