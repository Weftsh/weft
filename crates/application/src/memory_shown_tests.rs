use weft_adapter_fakes::MemoryServers;
use weft_domain::{
    AgentReport, EnvTarget, MemoryFigure, MemoryFigures, Move, MoveCause, MoveId, MovePhase, Placement,
    Project, ServerRecord, Spread, SpreadPhase, TeamId, Timestamp,
};
use weft_ports::ServerStore;
use weft_testkit::block_on;
use weft_testkit::project_store::project;

use super::*;
use crate::placing::Figures;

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
    let older_agent = older_agent.map(|server| OlderAgent { server: id(server), spread_mb: None });
    MemoryNow { aside_mb, next_mb, older_agent }
}

/// `shop`, live on `srv_1` with `aside_mb`, set to `figure` and spread to `spreads`, each 512 MB as an older agent has it.
fn spread(figure: &str, on: &[(&str, bool)], aside_mb: u64, spreads: &[(&str, SpreadPhase)]) -> WhereTo {
    let (shop, now) = (shop(figure), Timestamp::from_millis(5));
    let spreads: Vec<Spread> = spreads
        .iter()
        .map(|(server, phase)| Spread {
            team: TeamId::first(),
            project: shop.id.clone(),
            server: id(server),
            memory_mb: 512,
            phase: *phase,
            made_at: now,
            left_at: None,
        })
        .collect();
    WhereTo::among(&[shop], servers(on), vec![placed("srv_1", aside_mb)], vec![], &spreads, now)
}

fn production(to: &WhereTo) -> MemoryNow {
    to.memory_of(&(shop("default").id, PRODUCTION))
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

const SPREAD_TO_OLDER: [(&str, bool); 2] = [("srv_1", true), ("srv_2", false)];

/// The review of #1878: production was said to have 128 MB, while a spread went on serving it at 512.
#[test]
fn a_spread_on_an_older_agent_is_named_with_what_it_has_before_the_deploy_and_after() {
    for phase in [SpreadPhase::Starting, SpreadPhase::Serving] {
        for aside_mb in [512, 128] {
            let named = OlderAgent { server: id("srv_2"), spread_mb: Some(512) };
            let expected = MemoryNow { older_agent: Some(named), ..now(Some(aside_mb), 128, None) };
            let to = spread("128", &SPREAD_TO_OLDER, aside_mb, &[("srv_2", phase)]);
            assert_eq!(production(&to), expected, "{phase:?}, {aside_mb} MB at home");
        }
    }
}

#[test]
fn a_spread_that_has_what_the_project_says_or_ends_is_not_named() {
    let serving = [("srv_2", SpreadPhase::Serving)];
    // A deploy with more than an older agent gives ends the spread there (decision 1028, choice 1).
    for (figure, next_mb) in [("default", 512), ("512", 512), ("1024", 1024)] {
        let to = spread(figure, &SPREAD_TO_OLDER, 512, &serving);
        assert_eq!(production(&to), now(Some(512), next_mb, None), "{figure}");
    }
    let leaving = spread("128", &SPREAD_TO_OLDER, 128, &[("srv_2", SpreadPhase::Leaving)]);
    assert_eq!(production(&leaving), now(Some(128), 128, None), "leaving");
    let updated = spread("128", &[("srv_1", true), ("srv_2", true)], 128, &serving);
    assert_eq!(production(&updated), now(Some(128), 128, None), "its agent takes figures");
}

#[test]
fn previews_are_told_nothing_of_productions_spread() {
    let figures = MemoryFigures {
        previews: MemoryFigure::parse("128").unwrap(),
        production: MemoryFigure::parse("128").unwrap(),
    };
    let to = spread("128", &SPREAD_TO_OLDER, 128, &[("srv_2", SpreadPhase::Serving)]);
    let to = WhereTo { figures: Figures::of(&[Project { memory: figures, ..shop("128") }]), ..to };
    assert_eq!(to.memory_of(&(shop("128").id, EnvTarget::Preview)), now(None, 128, None));
}

#[test]
fn an_older_home_is_named_before_any_spread_and_of_the_spreads_the_lowest_id() {
    let (serving, starting) = (SpreadPhase::Serving, SpreadPhase::Starting);
    let to = spread("128", &[("srv_1", false), ("srv_2", false)], 512, &[("srv_2", serving)]);
    assert_eq!(production(&to), now(Some(512), 512, Some("srv_1")));
    let three = [("srv_1", true), ("srv_2", false), ("srv_3", false)];
    let to = spread("128", &three, 128, &[("srv_3", serving), ("srv_2", starting)]);
    assert_eq!(production(&to).older_agent, Some(OlderAgent { server: id("srv_2"), spread_mb: Some(512) }));
}
