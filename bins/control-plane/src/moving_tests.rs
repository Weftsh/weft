//! Which teams the moves loop takes a turn for, and the figures it settles for every team.

use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, MemoryFigure, MemoryFigures, MoveCause, MoveId, MovePhase, Placement,
    ProjectId, ServerId, ServerLabel, SpreadPhase, Wants,
};
use weft_ports::{FigureStore, ProjectStore};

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

/// `AppMemoryMC.must-fail-once.cfg`: nothing looks at a deploy again after its report, so the loop does, for every team.
#[tokio::test]
async fn sets_less_aside_in_a_team_with_no_move_no_drain_and_no_spread_and_its_held_claims_look_again() {
    let state = crate::http::tests::state();
    let shop = crate::fixtures::project("shop");
    let (id, server, now) = (shop.id.clone(), ServerId::parse("srv_1").unwrap(), state.clock.now());
    state.projects.create(shop.clone()).await.unwrap();
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
    state.servers.seen(&server, &shop.team, &report, now).await.unwrap();
    let environment = EnvTarget::Production;
    let app = Placement {
        project: id.clone(),
        environment,
        server: server.clone(),
        memory_mb: 512,
        placed_at: now,
    };
    state.servers.place(app).await.unwrap().unwrap();
    let deploy = state.deployments().start(&shop, "main", None).await.unwrap();
    let figures = MemoryFigures { production: MemoryFigure::parse("128").unwrap(), ..Default::default() };
    let (project, made_at) = (id.clone(), deploy.created_at);
    let wants = Wants { project, environment, server, deploy: deploy.id.clone(), made_at, figures };
    let aside = async || state.servers.placements().await.unwrap().remove(0).memory_mb;

    let changes = state.changes.subscribe_all();
    assert_eq!(step_every_team(&state).await, [], "nobody has the say");
    state.servers.hand_memory(&wants).await.unwrap().unwrap();
    assert_eq!((step_every_team(&state).await, aside().await), (vec![], 512), "it is not live yet");
    assert!(!changes.has_changed().unwrap());
    // Without the step a report takes, as when a move held room or the store failed just then.
    state.deployments().finish(&id, &deploy.id, BuildEnd::Ready, vec![], None, None).await.unwrap();
    assert_eq!((step_every_team(&state).await, aside().await), (vec![(shop.team, Ok(true))], 128));
    assert!(changes.has_changed().unwrap(), "its servers hear the new figure");
    assert_eq!(step_every_team(&state).await, [], "once");
}
