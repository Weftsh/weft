use weft_adapter_fakes::MemoryServers;
use weft_domain::{
    AgentReport, EnvTarget, MemoryFigure, MemoryFigures, Move, MoveCause, MoveId, MovePhase, Placement,
    Project, ServerRecord, TeamId, Timestamp,
};
use weft_ports::ServerStore;
use weft_testkit::block_on;
use weft_testkit::project_store::project;

use super::*;

const PRODUCTION: EnvTarget = EnvTarget::Production;

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

/// The team's servers, each with whether its agent takes figures.
fn servers(each: &[(&str, bool)]) -> Vec<ServerRecord> {
    let (store, team) = (MemoryServers::default(), TeamId::first());
    for (server, takes_memory) in each {
        let report = AgentReport { takes_memory: *takes_memory, ..AgentReport::new("0.5.0", Some(4096)) };
        block_on(store.seen(&id(server), &team, &report, Timestamp::from_millis(5))).unwrap();
    }
    block_on(store.list(&team)).unwrap()
}

/// `shop`, whose production is set to `figure`.
fn shop(figure: &str) -> Project {
    let production = MemoryFigure::parse(figure).unwrap();
    let memory = MemoryFigures { production, ..MemoryFigures::default() };
    Project { memory, ..project("prj_shop", TeamId::first().as_str(), "shop") }
}

fn placed(server: &str, memory_mb: u64) -> Placement {
    Placement {
        project: shop("default").id,
        environment: PRODUCTION,
        server: id(server),
        memory_mb,
        placed_at: Timestamp::from_millis(5),
    }
}

fn memory(figure: &str, on: &[(&str, bool)], placed: Option<Placement>, moving: Vec<Move>) -> MemoryNow {
    let (shop, now) = (shop(figure), Timestamp::from_millis(5));
    let app = (shop.id.clone(), PRODUCTION);
    let placements = placed.into_iter().collect();
    WhereTo::among(&[shop], servers(on), placements, moving, &[], now).memory_of(&app)
}

fn now(aside_mb: Option<u64>, next_mb: u64, older_agent: Option<&str>) -> MemoryNow {
    MemoryNow { aside_mb, next_mb, older_agent: older_agent.map(id) }
}

#[test]
fn a_changed_setting_is_what_the_next_deploy_gets() {
    let there = || Some(placed("srv_1", 512));
    assert_eq!(memory("default", &[("srv_1", true)], there(), vec![]), now(Some(512), 512, None));
    assert_eq!(memory("128", &[("srv_1", true)], there(), vec![]), now(Some(512), 128, None));
}

#[test]
fn a_server_whose_agent_takes_no_figures_is_named_where_the_app_gets_another_than_its_own() {
    let there = || Some(placed("srv_1", 512));
    assert_eq!(memory("128", &[("srv_1", false)], there(), vec![]), now(Some(512), 512, Some("srv_1")));
    for same in ["default", "512"] {
        assert_eq!(memory(same, &[("srv_1", false)], there(), vec![]), now(Some(512), 512, None), "{same}");
    }
}

#[test]
fn an_app_that_no_server_has_goes_by_the_server_it_would_go_to() {
    assert_eq!(memory("128", &[], None, vec![]), now(None, 128, None), "none yet");
    assert_eq!(memory("128", &[("srv_1", false)], None, vec![]), now(None, 512, Some("srv_1")));
    let either = [("srv_1", false), ("srv_2", true)];
    assert_eq!(memory("128", &either, None, vec![]), now(None, 128, None), "it goes to srv_2 first");
}

#[test]
fn an_app_on_its_way_goes_by_the_server_it_moves_to() {
    let at = Timestamp::from_millis(5);
    let moving = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: shop("128").id,
        environment: PRODUCTION,
        from: id("srv_1"),
        to: id("srv_2"),
        memory_mb: 128,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at,
        changed_at: at,
        why: None,
        led_at: None,
        names_at: None,
    };
    let both = [("srv_1", false), ("srv_2", true)];
    assert_eq!(memory("128", &both, Some(placed("srv_1", 512)), vec![moving]), now(Some(512), 128, None));
}
