//! Each reason a team's turn is taken for, alone, and one just short of it. That no reason is missing is the control
//! plane's property test (`bins/control-plane/src/moving_tests.rs`).

use std::time::Duration;

use weft_domain::abuse::TakenDownBy;
use weft_domain::moves::{FORWARD_WINDOW, START_DEADLINE, SWITCH_DEADLINE};
use weft_domain::{
    AgentReport, EnvTarget, MoveCause, MoveId, MovePhase, OFFLINE_AFTER, ProjectId, ProjectSlug, RepoRef,
    ServerId,
};

use super::*;

#[path = "moves_due_memory_tests.rs"]
mod memory;

const NOW: Timestamp = Timestamp::from_millis(1_000_000_000);
const SECOND: Duration = Duration::from_secs(1);

fn ago(wait: Duration) -> Timestamp {
    Timestamp::from_millis(NOW.as_millis() - u64::try_from(wait.as_millis()).unwrap())
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// What was read, with nothing due in it: `shop`'s production has been booked to move from srv_1 to srv_2 a moment ago,
/// both of `team_a`, and `team_b` has two servers that run nothing.
struct Read {
    moves: Vec<Move>,
    unrouted: bool,
    fleet: Vec<ServerRecord>,
    placements: Vec<Placement>,
    spreads: Vec<Spread>,
    projects: Vec<Project>,
    taken_down: Vec<Takedown>,
    waiting: Vec<Job>,
    names_published: bool,
}

fn read() -> Read {
    let of = |id, of| ServerRecord::new(server(id), team(of), &AgentReport::new("0.3.0", Some(4096)), NOW);
    let project = ProjectId::parse("shop").unwrap();
    let production = EnvTarget::Production;
    Read {
        moves: vec![Move {
            id: MoveId::parse("mov_1").unwrap(),
            team: team("team_a"),
            project: project.clone(),
            environment: production,
            from: server("srv_1"),
            to: server("srv_2"),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: NOW,
            changed_at: NOW,
            names_at: None,
            led_at: None,
            why: None,
        }],
        unrouted: false,
        fleet: vec![
            of("srv_1", "team_a"),
            of("srv_2", "team_a"),
            of("srv_3", "team_b"),
            of("srv_4", "team_b"),
        ],
        placements: vec![Placement {
            project: project.clone(),
            environment: production,
            server: server("srv_1"),
            memory_mb: 512,
            placed_at: NOW,
        }],
        spreads: Vec::new(),
        projects: vec![shop(project)],
        taken_down: Vec::new(),
        waiting: Vec::new(),
        names_published: true,
    }
}

fn shop(id: ProjectId) -> Project {
    Project {
        id,
        team: team("team_a"),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: Default::default(),
        freeze: Default::default(),
        memory: Default::default(),
        firewall: Default::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: NOW,
    }
}

impl Read {
    /// The only move, last changed at `changed_at`, its visitors led and its names moved when these say.
    fn moved(
        &mut self,
        phase: MovePhase,
        changed_at: Timestamp,
        led: Option<Timestamp>,
        names: Option<Timestamp>,
    ) {
        let moving = &mut self.moves[0];
        (moving.phase, moving.changed_at) = (phase, changed_at);
        (moving.led_at, moving.names_at) = (led, names);
    }

    /// No move, and a spread of `shop` on srv_2 in `phase`.
    fn spread(&mut self, phase: SpreadPhase) {
        self.moves.clear();
        self.spreads = vec![Spread {
            team: team("team_a"),
            project: ProjectId::parse("shop").unwrap(),
            server: server("srv_2"),
            memory_mb: 512,
            phase,
            made_at: NOW,
            left_at: None,
        }];
    }

    fn due(&self) -> Vec<String> {
        let unrouted: Vec<&Move> = self.moves.iter().filter(|_| self.unrouted).collect();
        let look = MovesLook {
            moves: &self.moves,
            unrouted: &unrouted,
            fleet: &self.fleet,
            placements: &self.placements,
            spreads: &self.spreads,
            projects: &self.projects,
            taken_down: &self.taken_down,
            short: &short_of_memory(&self.fleet, &self.placements, &self.projects),
            waiting: &self.waiting,
        };
        look.due(NOW, self.names_published).iter().map(ToString::to_string).collect()
    }
}

/// `team_a` alone is due as `so` has it, and nobody is as `short_of_it` has it.
#[track_caller]
fn due_alone(so: impl Fn(&mut Read), short_of_it: impl Fn(&mut Read)) {
    let (mut is, mut is_not) = (read(), read());
    so(&mut is);
    short_of_it(&mut is_not);
    assert_eq!(is.due(), ["team_a"]);
    assert_eq!(is_not.due(), [""; 0]);
}

#[test]
fn a_move_that_waits_to_be_led() {
    let led = Some(ago(SECOND));
    due_alone(
        |r| r.moved(MovePhase::Switched, NOW, None, None),
        |r| r.moved(MovePhase::Switched, NOW, led, None),
    );
    due_alone(
        |r| r.moved(MovePhase::Started, NOW, None, led),
        |r| r.moved(MovePhase::Started, NOW, led, led),
    );
}

#[test]
fn a_move_that_never_switched_in_time() {
    due_alone(
        |r| r.moves[0].booked_at = ago(SWITCH_DEADLINE),
        |r| r.moves[0].booked_at = ago(SWITCH_DEADLINE - SECOND),
    );
}

#[test]
fn a_move_onto_a_server_that_is_offline_or_gone() {
    due_alone(
        |r| r.fleet[1].last_seen = ago(OFFLINE_AFTER),
        |r| r.fleet[1].last_seen = ago(OFFLINE_AFTER - SECOND),
    );
    // The server it leaves may be quiet: the deadline ends that.
    due_alone(|r| drop(r.fleet.remove(1)), |r| drop(r.fleet.remove(0)));
    // Once it has switched, its target's silence is the failover's.
    let led = Some(NOW);
    assert_eq!(due_of(|r| (r.fleet.clear(), r.moved(MovePhase::Switched, NOW, led, led))), [""; 0]);
}

fn due_of<T>(so: impl Fn(&mut Read) -> T) -> Vec<String> {
    let mut read = read();
    so(&mut read);
    read.due()
}

#[test]
fn a_move_whose_target_never_said_it_runs_the_app() {
    let at = |wait| move |r: &mut Read| r.moved(MovePhase::Switched, ago(wait), Some(NOW), None);
    due_alone(at(START_DEADLINE), at(START_DEADLINE - SECOND));
}

#[test]
fn a_move_whose_names_nobody_else_records() {
    let led = |published| {
        move |r: &mut Read| {
            r.moved(MovePhase::Started, NOW, Some(NOW), None);
            r.names_published = published;
        }
    };
    due_alone(led(false), led(true));
}

#[test]
fn a_move_whose_window_is_over() {
    let passed = |led, names| {
        move |r: &mut Read| r.moved(MovePhase::Started, ago(led), Some(ago(led)), Some(ago(names)))
    };
    due_alone(passed(FORWARD_WINDOW, FORWARD_WINDOW), passed(FORWARD_WINDOW - SECOND, FORWARD_WINDOW));
    due_alone(passed(FORWARD_WINDOW, FORWARD_WINDOW), passed(FORWARD_WINDOW, FORWARD_WINDOW - SECOND));
}

#[test]
fn a_move_of_an_app_nothing_routes() {
    due_alone(|r| r.unrouted = true, |r| r.unrouted = false);
}

#[test]
fn a_server_that_drains_and_still_has_an_app() {
    let drains = |r: &mut Read| r.fleet[0].standing = Standing::Draining;
    let drains_unmoved = |r: &mut Read| (drains(r), r.moves.clear()).0;
    due_alone(drains_unmoved, |r| r.moves.clear());
    // Empty.
    due_alone(drains_unmoved, |r| (drains_unmoved(r), r.placements.clear()).0);
    // Its app is on its way.
    due_alone(drains_unmoved, drains);
    // Another app is, and one at a time leaves a server.
    let another = |phase| {
        move |r: &mut Read| {
            drains(r);
            r.moved(phase, NOW, Some(NOW), Some(NOW));
            r.moves[0].environment = EnvTarget::Preview;
        }
    };
    due_alone(another(MovePhase::Started), another(MovePhase::Switched));
}

#[test]
fn a_spread_that_leaves() {
    due_alone(|r| r.spread(SpreadPhase::Leaving), |r| r.spread(SpreadPhase::Serving));
}

#[test]
fn a_spread_of_a_project_that_spreads_no_more() {
    for phase in [SpreadPhase::Starting, SpreadPhase::Serving] {
        let still = |r: &mut Read| r.spread(phase);
        due_alone(|r| (still(r), r.projects[0].access.private = true).0, still);
        let stop = |r: &mut Read| r.projects[0].stopped = weft_testkit::stopped_project().stopped;
        due_alone(|r| (still(r), stop(r)).0, still);
        due_alone(|r| (still(r), r.projects.clear()).0, still);
        let down = |project: &str| Takedown {
            project: ProjectId::parse(project).unwrap(),
            by: TakenDownBy::Operator,
            reason: "phishing".to_owned(),
            at: NOW,
        };
        due_alone(
            |r| (still(r), r.taken_down.push(down("shop"))).0,
            |r| (still(r), r.taken_down.push(down("docs"))).0,
        );
    }
}

#[test]
fn one_teams_rows_never_make_another_due() {
    // `team_b` drains an empty server, and `team_a` has a move that is overdue and a server that drains.
    let due = due_of(|r| {
        r.fleet[2].standing = Standing::Draining;
        r.fleet[0].standing = Standing::Draining;
        r.moves[0].booked_at = ago(SWITCH_DEADLINE);
    });
    assert_eq!(due, ["team_a"]);
    // And the other way round.
    let due = due_of(|r| {
        r.fleet[2].standing = Standing::Draining;
        r.placements.push(Placement {
            server: server("srv_3"),
            environment: EnvTarget::Preview,
            ..r.placements[0].clone()
        });
    });
    assert_eq!(due, ["team_b"]);
}
