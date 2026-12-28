//! Which teams the moves loop takes a turn for, and the figures it settles for every team.

#[path = "moving_memory_tests.rs"]
mod memory;

use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use weft_adapter_fakes::ManualClock;
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{
    AgentReport, BuildEnd, EnvTarget, MemoryFigure, MemoryFigures, MoveCause, MoveEvent, MoveId, MovePhase,
    Placement, Project, ServerId, ServerLabel, SpreadEvent, SpreadPhase, Standing, Wants,
};
use weft_ports::{ActivityStore, FigureStore};

use super::*;
use crate::state::InMemory;

type Plane = AppState<InMemory>;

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
    state.servers.hand_memory(&wants, &|_| None).await.unwrap().unwrap();
    assert_eq!((step_every_team(&state).await, aside().await), (vec![], 512), "it is not live yet");
    assert!(!changes.has_changed().unwrap());
    // Without the step a report takes, as when a move held room or the store failed just then.
    state.deployments().finish(&id, &deploy.id, BuildEnd::Ready, vec![], None, None).await.unwrap();
    assert_eq!((step_every_team(&state).await, aside().await), (vec![(shop.team, Ok(true))], 128));
    assert!(changes.has_changed().unwrap(), "its servers hear the new figure");
    assert_eq!(step_every_team(&state).await, [], "once");
}

/// Seconds ago, on both sides of every deadline a turn goes by.
const AGO: [u64; 9] = [0, 59, 60, 599, 600, 899, 900, 2_699, 2_700];

/// How far an app's move is, by the steps taken, and how long ago it was booked, took its last step, was led and had its
/// names moved.
type Moved = (usize, u64, u64, Option<u64>, Option<u64>);

/// An app of one of two teams, by its place in the list: its project, where it runs, and what moves or spreads it.
#[derive(Debug, Clone)]
struct Runs {
    previews: bool,
    private: bool,
    down: bool,
    routed: bool,
    /// Which of the team's three servers it is placed on, and which it moves or spreads to.
    home: usize,
    to: usize,
    moves: Option<Moved>,
    /// How far its spread is, by the steps taken, and how long ago its names left it.
    spread: Option<(usize, Option<u64>)>,
}

/// How long ago a server called, whether it drains, and whether it is removed if it can be.
type Stands = (u64, bool, bool);

fn worlds() -> impl Strategy<Value = (Vec<Stands>, Vec<Runs>, bool)> {
    let ago = || prop::sample::select(&AGO[..]);
    let maybe = || prop::option::of(ago());
    let moves = prop::option::of((0usize..4, ago(), ago(), maybe(), maybe()));
    let spread = prop::option::of((0usize..3, maybe()));
    let rarely = || prop::bool::weighted(0.2);
    let app = (rarely(), rarely(), rarely(), prop::bool::weighted(0.8), 0usize..3, 0usize..3, moves, spread);
    let app = app.prop_map(|(previews, private, down, routed, home, to, moves, spread)| Runs {
        previews,
        private,
        down,
        routed,
        home,
        to,
        moves,
        spread,
    });
    let quiet = prop_oneof![6 => Just(0), 1 => Just(59), 1 => Just(60)];
    let stands = (quiet, prop::bool::weighted(0.3), any::<bool>());
    (prop::collection::vec(stands, 6), prop::collection::vec(app, 1..6), any::<bool>())
}

const NOW: Timestamp = Timestamp::from_millis(100_000_000);

fn ago(seconds: u64) -> Timestamp {
    Timestamp::from_millis(NOW.as_millis() - seconds * 1_000)
}

/// The team and the id of the server at `at`: three of `team_0`, then three of `team_1`.
fn of_team(at: usize) -> (TeamId, ServerId) {
    (team(&format!("team_{}", at / 3)), ServerId::parse(&format!("srv_{at}")).unwrap())
}

/// A control plane with these servers and apps, each written as the control plane writes it; what the stores refuse is
/// not there.
async fn plane((servers, apps, names_published): &(Vec<Stands>, Vec<Runs>, bool)) -> Plane {
    let mut state = crate::http::tests::state();
    state.clock = std::sync::Arc::new(ManualClock::at(NOW.as_millis()));
    state.names_published.store(*names_published, Ordering::Relaxed);
    for at in 0..servers.len() {
        calls(&state, at, NOW).await;
    }
    for (i, app) in apps.iter().enumerate() {
        runs_app(&state, i, app).await;
    }
    for (at, stands) in servers.iter().enumerate() {
        stands_as(&state, at, *stands).await;
    }
    state
}

async fn calls(state: &Plane, at: usize, when: Timestamp) {
    let (team, server) = of_team(at);
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.3.0", Some(65_536)) };
    assert!(state.servers.seen(&server, &team, &report, when).await.unwrap());
}

async fn stands_as(state: &Plane, at: usize, (quiet, drains, removed): Stands) {
    let (_, server) = of_team(at);
    if drains {
        state.servers.stand(&server, Standing::Active, Standing::Draining, false).await.unwrap();
    }
    if drains && removed {
        state.servers.retire(&server).await.unwrap();
    }
    calls(state, at, ago(quiet)).await;
}

/// `app`, the `i`th.
async fn runs_app(state: &Plane, i: usize, app: &Runs) {
    let (environment, branch) =
        if app.previews { (EnvTarget::Preview, "feature") } else { (EnvTarget::Production, "main") };
    let first = i % 2 * 3;
    let ((team, from), (_, to)) = (of_team(first + app.home), of_team(first + app.to));
    let mut project = Project { team, ..crate::fixtures::project(&format!("app-{i}")) };
    project.access.private = app.private;
    state.projects.create(project.clone()).await.unwrap();
    if app.routed {
        let deploy = state.deployments().start(&project, branch, Some("a".repeat(40))).await.unwrap();
        state
            .deployments()
            .finish(&project.id, &deploy.id, BuildEnd::Ready, vec![], None, None)
            .await
            .unwrap();
    }
    let (Project { id, team, .. }, server) = (project, from.clone());
    let placement = Placement { project: id.clone(), environment, server, memory_mb: 512, placed_at: NOW };
    state.servers.place(placement).await.unwrap().unwrap();
    if let Some(moved) = app.moves {
        let (project, to, mov) = (id.clone(), to.clone(), MoveId::parse(&format!("mov_{i}")).unwrap());
        let booked = moving(team.as_str(), MovePhase::Booked);
        moves(state, Move { id: mov, project, environment, from, to, ..booked }, moved).await;
    }
    if let Some((steps, left)) = app.spread {
        let starts = spread(team.as_str(), SpreadPhase::Starting);
        spreads(state, Spread { project: id.clone(), server: to, ..starts }, steps, left).await;
    }
    if app.down {
        take_down(state, &id).await;
    }
}

async fn moves(state: &Plane, booking: Move, (steps, booked, changed, led, names): Moved) {
    let (stores, id) = (&*state.servers, booking.id.clone());
    if !stores.book(Move { booked_at: ago(booked), ..booking }).await.unwrap() {
        return;
    }
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start].into_iter().take(steps) {
        assert!(stores.advance(&id, event, ago(changed), None).await.unwrap());
    }
    if let Some(led) = led {
        stores.lead(&id, ago(led)).await.unwrap();
    }
    if let Some(names) = names.filter(|_| steps > 1) {
        stores.names_moved(&id, ago(names)).await.unwrap();
    }
}

async fn spreads(state: &Plane, starts: Spread, steps: usize, left: Option<u64>) {
    let (stores, project, server) = (&*state.servers, starts.project.clone(), starts.server.clone());
    stores.spread(starts, ago(60)).await.unwrap();
    for event in [SpreadEvent::Serve, SpreadEvent::End].into_iter().take(steps) {
        stores.advance_spread(&project, &server, event).await.unwrap();
    }
    if let Some(left) = left {
        stores.names_left(&project, &server, ago(left)).await.unwrap();
    }
}

async fn take_down(state: &Plane, project: &ProjectId) {
    let (by, reason) = (TakenDownBy::Operator, "phishing".to_owned());
    let down = Takedown { project: project.clone(), by, reason, at: NOW };
    state.reports.take_down(&down).await.unwrap();
}

/// Every row a turn may write, of every team.
async fn rows(state: &Plane) -> String {
    let stores = &*state.servers;
    let mut rows = format!("{:?}{:?}", stores.placements().await, stores.spreads().await);
    for (team, server) in (0..6).map(of_team) {
        rows += &format!("{:?}{:?}", stores.list(&team).await, stores.moves_off(&server).await);
        rows += &format!("{:?}", state.activity.recent(&team, 1_000).await);
    }
    rows
}

/// What keeps the look (`MovesLook`) and a turn from growing apart.
#[test]
fn a_team_the_look_passes_over_has_nothing_a_turn_would_do() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    // How many teams with a move, a drain, a spread and too little memory were passed over: with none, this says nothing.
    let passed_over = [const { Cell::new(0) }; 4];
    let held = TestRunner::default().run(&(worlds(), memory::wanted()), |(world, wanted)| {
        runtime.block_on(async {
            let state = plane(&world).await;
            memory::want_more(&state, &wanted).await;
            let looked = look(&state, world.2).await.unwrap();
            prop_assert!(looked.due.is_subset(&looked.teams));
            for team in ["team_0", "team_1"].map(team).iter().filter(|team| !looked.due.contains(team)) {
                let short = looked.short.get(team).map_or(&[][..], Vec::as_slice);
                let stores = &*state.servers;
                let drains = stores.list(team).await.unwrap().iter().any(drains);
                let moves = !stores.moving_in(team).await.unwrap().is_empty();
                let spreads = !stores.spreads_in(team).await.unwrap().is_empty();
                for (seen, had) in passed_over.iter().zip([moves, drains, spreads, !short.is_empty()]) {
                    seen.set(seen.get() + usize::from(had));
                }
                let before = rows(&state).await;
                prop_assert_eq!(
                    step_team(&state, team, world.2, LedBy::Anything, short)
                        .await
                        .map(|(changed, _)| changed),
                    Ok(false),
                    "{}",
                    team
                );
                prop_assert_eq!(rows(&state).await, before, "{}", team);
            }
            Ok(())
        })
    });
    held.unwrap();
    let passed_over = passed_over.map(Cell::into_inner);
    assert!(passed_over.iter().all(|teams| *teams > 0), "{passed_over:?}");
}

/// An app of `team_0` on its first server, routed.
fn runs() -> Runs {
    let (moves, spread) = (None, None);
    Runs { previews: false, private: false, down: false, routed: true, home: 0, to: 1, moves, spread }
}

const STANDS: Stands = (0, false, false);

/// `UnroutedMovesMC.must-fail-again.cfg`, with a look as old as the pass is long: the look says only who takes a turn.
#[tokio::test]
async fn an_app_put_back_between_the_look_and_its_teams_turn_keeps_its_move() {
    let moves = Some((0, 0, 0, None, None));
    let state = plane(&(vec![STANDS; 6], vec![Runs { moves, down: true, ..runs() }], true)).await;
    let project = ProjectId::parse("prj_app-0").unwrap();
    assert_eq!(look(&state, true).await.unwrap().due, BTreeSet::from([team("team_0")]));
    state.reports.put_back_once_read(&project);
    let turns = step_every_team(&state).await;
    assert_eq!(state.reports.takedown_of(&project).await.unwrap(), None, "the look came first");
    assert_eq!(turns, [(team("team_0"), Ok(false))]);
    let moves: Vec<MovePhase> = state.servers.moving().await.unwrap().iter().map(|m| m.phase).collect();
    assert_eq!(moves, [MovePhase::Booked]);
}

#[tokio::test]
async fn where_what_is_due_cannot_be_told_every_team_takes_its_turn_and_the_log_says_so() {
    weft_testkit::heard_on_every_thread();
    // `team_0` has a spread that serves, and `team_1` an empty server that drains.
    let mut servers = vec![STANDS; 6];
    servers[3].1 = true;
    let state = plane(&(servers, vec![Runs { spread: Some((1, None)), ..runs() }], true)).await;
    let [ours, theirs] = ["team_0", "team_1"].map(team);
    let both = BTreeSet::from([ours.clone(), theirs.clone()]);
    let looked = look(&state, true).await.unwrap();
    assert_eq!((looked.teams, looked.due), (both.clone(), BTreeSet::new()));
    state.projects.fail(true);
    let (looked, said) = weft_testkit::traced_through(look(&state, true)).await;
    assert_eq!(looked.unwrap().due, both);
    let warned = said.iter().filter(|line| format!("{line:?}").contains("each takes its turn")).count();
    assert_eq!(warned, 1, "{said:?}");
    // The trouble is the first team's alone.
    let turns = step_every_team(&state).await;
    assert!(matches!(&turns[..], [(a, Err(_)), (b, Ok(false))] if (a, b) == (&ours, &theirs)), "{turns:?}");
}
