//! Each line of the rule, in its order. shop runs on srv_1 with 512 MB, and its next deploy needs 2048.

use proptest::prelude::*;

use super::*;
use crate::ids::{MoveId, ProjectId, RevisionId};
use crate::moves::MovePhase;
use crate::server::AgentReport;
use crate::spreads::SpreadPhase;
use crate::{Arch, MemoryFigure, Revision, RevisionStatus, ServerLabel, only_build_here, points_by_address};

mod memory_moves_new_server_tests;

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

/// `project`'s production on `server`.
fn placed(project: &str, server: &str, memory_mb: u64) -> Placement {
    let project = ProjectId::parse(project).unwrap();
    Placement { project, environment: EnvTarget::Production, server: id(server), memory_mb, placed_at: NOW }
}

/// An online server that takes every app and figure, on x86_64.
fn server(name: &str, memory_mb: u64) -> ServerRecord {
    let report = AgentReport {
        takes_memory: true,
        arch: Some(Arch::X86_64),
        ..AgentReport::new("0.1.0", Some(memory_mb))
    };
    ServerRecord::new(id(name), TeamId::first(), &report, NOW)
}

/// A move of `project`'s production, whose phase last changed at `changed`.
fn a_move(project: &str, (from, to): (&str, &str), phase: MovePhase, changed: u64) -> Move {
    let Placement { project, environment, .. } = placed(project, from, 0);
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project,
        environment,
        from: id(from),
        to: id(to),
        memory_mb: 512,
        phase,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(changed),
        names_at: None,
        led_at: None,
        why: Some(format!("{to} could not stage its build")),
    }
}

fn spread(project: &str, server: &str) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse(project).unwrap(),
        server: id(server),
        memory_mb: 512,
        phase: SpreadPhase::Serving,
        made_at: NOW,
        left_at: None,
    }
}

#[derive(Debug, Clone)]
struct World {
    app: Placement,
    taken_down: bool,
    pinned_by: Vec<CustomDomain>,
    only_build_here: Option<bool>,
    servers: Vec<ServerRecord>,
    others: Vec<Placement>,
    moves: Vec<Move>,
    spreads: Vec<Spread>,
    cancelled: Vec<Move>,
}

/// srv_1 is full, and each of `others` has that much memory, all of it free.
fn world(others: &[(&str, u64)]) -> World {
    let others = others.iter().map(|(name, memory_mb)| server(name, *memory_mb));
    World {
        app: placed("shop", "srv_1", 512),
        taken_down: false,
        pinned_by: Vec::new(),
        only_build_here: Some(false),
        servers: std::iter::once(server("srv_1", 1024)).chain(others).collect(),
        others: Vec::new(),
        moves: Vec::new(),
        spreads: Vec::new(),
        cancelled: Vec::new(),
    }
}

impl World {
    fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self
    }

    fn server(&mut self, name: &str) -> &mut ServerRecord {
        self.servers.iter_mut().find(|s| s.id == id(name)).unwrap()
    }

    fn cancels(&mut self, server: &str, at: u64) {
        self.cancelled.push(a_move("shop", ("srv_1", server), MovePhase::Cancelled, at));
    }

    fn asked<T>(&self, ask: impl FnOnce(&ShortOfMemory) -> T) -> T {
        let figure = MemoryFigure::parse("2048").unwrap();
        ask(&ShortOfMemory {
            app: &self.app,
            team: &TeamId::first(),
            figures: &MemoryFigures { production: figure, previews: figure },
            taken_down: self.taken_down,
            pinned_by: &self.pinned_by,
            only_build_here: self.only_build_here,
            servers: &self.servers,
            placements: &[std::slice::from_ref(&self.app), &self.others].concat(),
            moves: &self.moves,
            spreads: &self.spreads,
            cancelled: &self.cancelled,
            now: NOW,
        })
    }

    fn goes_to(&self, server: &str) {
        assert_eq!(self.asked(|s| s.decide()), MemoryMove::To { server: id(server), memory_mb: 2048 });
    }

    fn stays(&self, why: Stays) {
        assert_eq!(self.asked(|s| s.decide()), MemoryMove::Stays { memory_mb: 2048, why });
    }
}

/// srv_1 is full, and srv_2 has room.
fn roomy() -> World {
    world(&[("srv_2", 4096)])
}

fn cancelled(server: &str) -> Stays {
    Stays::Cancelled { server: id(server), why: Some(format!("{server} could not stage its build")) }
}

fn domain(name: &str) -> CustomDomain {
    CustomDomain::parse(name, &[]).unwrap()
}

/// srv_2, with the most room, is chosen until `change`, and srv_3 after it.
fn passes_by_srv_2(change: impl FnOnce(&mut World)) {
    let both = world(&[("srv_2", 8192), ("srv_3", 4096)]);
    both.goes_to("srv_2");
    both.with(change).goes_to("srv_3");
}

/// `Target` in `specs/tla/AppMemory.tla`: another server than its own, which has the room.
#[test]
fn takes_a_server_with_exactly_the_figure_free_and_none_with_a_megabyte_less() {
    world(&[("srv_2", 2048)]).goes_to("srv_2");
    let short = Stays::NoRoom { most_free_mb: 2047, server: id("srv_2") };
    world(&[("srv_2", 2047)]).stays(short.clone());
    // What is placed, booked and spread there is not free.
    let beside = |memory_mb| {
        world(&[("srv_2", memory_mb), ("srv_3", 512)]).with(|w| {
            w.others.push(placed("blog", "srv_2", 512));
            w.moves.push(a_move("docs", ("srv_4", "srv_2"), MovePhase::Started, 0));
            w.spreads.push(spread("blog", "srv_2"));
        })
    };
    beside(3072).goes_to("srv_2");
    beside(3071).stays(short.clone());
    let booked = a_move("docs", ("srv_4", "srv_2"), MovePhase::Booked, 0);
    world(&[("srv_2", 2559)]).with(|w| w.moves.push(booked)).stays(short);
}

#[test]
fn takes_only_a_server_of_its_team_that_takes_it_and_is_active_and_online() {
    passes_by_srv_2(|w| w.server("srv_2").labels = ServerLabel::parse_set("preview, build").unwrap());
    passes_by_srv_2(|w| w.server("srv_2").standing = Standing::Draining);
    passes_by_srv_2(|w| w.server("srv_2").last_seen = Timestamp::from_millis(0));
    passes_by_srv_2(|w| w.server("srv_2").team = TeamId::parse("team_other").unwrap());
}

#[test]
fn takes_only_a_server_whose_agent_takes_figures_and_not_one_known_to_have_another_processor() {
    passes_by_srv_2(|w| w.server("srv_2").takes_memory = false);
    passes_by_srv_2(|w| w.server("srv_2").arch = Some(Arch::Aarch64));
    roomy().with(|w| w.server("srv_2").arch = None).goes_to("srv_2");
}

#[test]
fn takes_no_server_that_another_move_is_under_way_at_or_that_runs_a_spread_of_it() {
    passes_by_srv_2(|w| w.moves.push(a_move("docs", ("srv_2", "srv_4"), MovePhase::Switched, 0)));
    passes_by_srv_2(|w| w.spreads.push(spread("shop", "srv_2")));
    // Another app's spread is in nobody's way, and its previews have none.
    roomy().with(|w| w.spreads.push(spread("blog", "srv_2"))).goes_to("srv_2");
    let previews = roomy().with(|w| {
        w.app.environment = EnvTarget::Preview;
        w.spreads.push(spread("shop", "srv_2"));
    });
    previews.goes_to("srv_2");
}

/// `AppMemoryMC.must-fail-again.cfg`: the one server with room would be booked again and again.
#[test]
fn takes_no_server_that_cancelled_a_move_for_this_deploy() {
    passes_by_srv_2(|w| w.cancels("srv_2", 5));
    roomy().with(|w| w.cancels("srv_2", 5)).stays(cancelled("srv_2"));
}

/// What makes a line of the second list true, and what it says.
type Line = (fn(&mut World), Stays);

/// Lines 1 to 6 of the second list, in their order, with either half of the third: each alone, and each with the next.
#[test]
fn says_the_first_line_that_is_true() {
    let halves: [Line; 2] = [
        (|w| w.only_build_here = Some(true), Stays::OnlyBuildHere),
        (|w| w.only_build_here = None, Stays::BuildUnknown),
    ];
    for third in halves {
        let own = Stays::Moving { to: id("srv_3"), cause: MoveCause::Drain, memory_mb: 512 };
        let lines: [Line; 7] = [
            (|w| w.taken_down = true, Stays::TakenDown),
            (
                |w| w.pinned_by = ["shop.example", "acme-shop.org"].map(domain).to_vec(),
                Stays::Pinned(domain("shop.example")),
            ),
            third,
            (|w| w.server("srv_1").standing = Standing::Draining, Stays::Draining),
            (|w| w.moves.push(a_move("shop", ("srv_4", "srv_3"), MovePhase::Started, 0)), own),
            (
                |w| w.moves.push(a_move("docs", ("srv_4", "srv_1"), MovePhase::Staged, 0)),
                Stays::AwaitsMove { server: id("srv_1") },
            ),
            (|w| w.cancels("srv_2", 5), cancelled("srv_2")),
        ];
        for (at, (change, why)) in lines.iter().enumerate() {
            roomy().with(change).stays(why.clone());
            if let Some((next, _)) = lines.get(at + 1) {
                roomy().with(change).with(next).stays(why.clone());
            }
        }
    }
}

#[test]
fn is_pinned_only_as_a_production_and_only_by_a_domain_that_reaches_it_by_address() {
    let domains = ["www.shop.example", "shop.example"].map(domain);
    let reached =
        |published| domains.iter().filter(move |d| points_by_address(d, published)).cloned().collect();
    let shop = roomy().with(|w| w.pinned_by = reached(true));
    shop.stays(Stays::Pinned(domains[1].clone()));
    shop.with(|w| w.app.environment = EnvTarget::Preview).goes_to("srv_2");
    roomy().with(|w| w.pinned_by = reached(false)).stays(Stays::Pinned(domains[0].clone()));
}

/// Decision 0071: a build of a commit is made again anywhere, and one from a folder is taken from the bucket.
#[test]
fn moves_with_a_commit_or_a_bucket() {
    let made = |commit: Option<&str>| Revision {
        id: RevisionId::parse("rev_1").unwrap(),
        project: ProjectId::parse("shop").unwrap(),
        branch: "main".to_owned(),
        environment: EnvTarget::Production,
        commit: commit.map(str::to_owned),
        commit_message: None,
        status: RevisionStatus::Ready,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        promoted_from: None,
        removed: None,
        created_at: NOW,
    };
    let (commit, folder) = (made(Some("3f2a1bc")), made(None));
    let asked = |bucket, revision| roomy().with(|w| w.only_build_here = only_build_here(bucket, &[revision]));
    for bucket in [None, Some(false), Some(true)] {
        asked(bucket, &commit).goes_to("srv_2");
    }
    asked(Some(true), &folder).goes_to("srv_2");
    asked(Some(false), &folder).stays(Stays::OnlyBuildHere);
    asked(None, &folder).stays(Stays::BuildUnknown);
}

/// Line 5, "a server with room does": one that would be chosen once its move is over.
#[test]
fn waits_for_a_busy_server_only_if_that_would_do() {
    let busy = roomy().with(|w| w.moves.push(a_move("docs", ("srv_2", "srv_4"), MovePhase::Switched, 0)));
    busy.stays(Stays::AwaitsMove { server: id("srv_2") });
    let over = a_move("shop", ("srv_2", "srv_1"), MovePhase::Done, 0);
    roomy().with(|w| w.moves.push(over)).goes_to("srv_2");
    let older = busy.clone().with(|w| w.server("srv_2").takes_memory = false);
    older.stays(Stays::OlderAgents(vec![id("srv_2")]));
    // Before line 6: another server cancelled.
    let both = busy.with(|w| {
        w.servers.push(server("srv_3", 4096));
        w.cancels("srv_3", 5);
    });
    both.stays(Stays::AwaitsMove { server: id("srv_2") });
}

#[test]
fn names_the_newest_move_that_a_server_with_room_cancelled() {
    let all = world(&[("srv_2", 4096), ("srv_3", 4096), ("srv_4", 1024)]).with(|w| {
        w.cancels("srv_2", 5);
        w.cancels("srv_3", 7);
        w.cancels("srv_4", 9);
    });
    all.stays(cancelled("srv_3"));
}

/// Lines 6 to 9, each alone on two servers, and each beside the next: the earliest names only its own.
#[test]
fn says_the_earliest_reason_that_a_server_with_room_is_passed_by_for() {
    type LineAt<'a> = (fn(&mut World, &str), &'a dyn Fn(Vec<ServerId>) -> Stays);
    let lines: [LineAt; 4] = [
        (|w, s| w.cancels(s, 5), &|ids| cancelled(ids[0].as_str())),
        (|w, s| w.server(s).takes_memory = false, &Stays::OlderAgents),
        (|w, s| w.server(s).arch = Some(Arch::Aarch64), &Stays::OtherProcessor),
        (|w, s| w.spreads.push(spread("shop", s)), &Stays::RunsSpread),
    ];
    // The servers are handed in out of their order, and named in it.
    let two = world(&[("srv_3", 4096), ("srv_2", 4096)]);
    for (at, (change, why)) in lines.iter().enumerate() {
        let alone = two.clone().with(|w| change(w, "srv_2")).with(|w| change(w, "srv_3"));
        if at > 0 {
            alone.stays(why(vec![id("srv_2"), id("srv_3")]));
        }
        let Some((next, _)) = lines.get(at + 1) else { continue };
        two.clone().with(|w| change(w, "srv_3")).with(|w| next(w, "srv_2")).stays(why(vec![id("srv_3")]));
        let one = roomy().with(|w| change(w, "srv_2")).with(|w| next(w, "srv_2"));
        one.stays(why(vec![id("srv_2")]));
    }
}

#[test]
fn names_the_most_room_on_another_server_that_takes_it_if_there_is_one() {
    let small = world(&[("srv_3", 700), ("srv_2", 700), ("srv_4", 600), ("srv_5", 900), ("srv_6", 900)])
        .with(|w| {
            w.server("srv_1").memory_mb = Some(2000);
            w.server("srv_5").standing = Standing::Draining;
            w.server("srv_6").labels = ServerLabel::parse_set("preview").unwrap();
        });
    small.stays(Stays::NoRoom { most_free_mb: 700, server: id("srv_2") });
    // Or that there is no such server.
    world(&[]).stays(Stays::NoOtherServer);
    roomy()
        .with(|w| w.server("srv_2").labels = ServerLabel::parse_set("preview").unwrap())
        .stays(Stays::NoOtherServer);
}

prop_compose! {
    /// srv_1 to srv_5 as anything may have left them, with moves of others, spreads and moves that were cancelled.
    fn any_world()(
        servers in prop::collection::vec((1024..6144_u64, 0..8_u8, 0..8_u8, 0..4_u8), 4),
        others in prop::collection::vec((1..6_u8, 128..1024_u64), 0..4),
        moves in prop::collection::vec((1..6_u8, 1..6_u8, 0..7_usize), 0..3),
        spreads in prop::collection::vec((prop::sample::select(vec!["shop", "blog"]), 2..6_u8), 0..3),
        cancelled in prop::collection::vec(2..6_u8, 0..3),
    ) -> World {
        let name = |n: u8| format!("srv_{n}");
        let mut world = world(&[]);
        for (n, (memory_mb, standing, seen, agent)) in (2..).zip(servers) {
            let mut one = server(&name(n), memory_mb);
            one.standing = if standing == 0 { Standing::Draining } else { Standing::Active };
            one.last_seen = if seen == 0 { Timestamp::from_millis(0) } else { NOW };
            one.takes_memory = agent > 0;
            world.servers.push(one);
        }
        world.others = others.iter().map(|(n, mb)| placed("blog", &name(*n), *mb)).collect();
        for (from, to, phase) in moves {
            world.moves.push(a_move("docs", (&name(from), &name(to)), MovePhase::ALL[phase], 0));
        }
        world.spreads = spreads.iter().map(|(app, n)| spread(app, &name(*n))).collect();
        cancelled.iter().for_each(|n| world.cancels(&name(*n), 5));
        world
    }
}

proptest! {
    #[test]
    fn a_server_it_names_has_the_figure_free_and_may_take_it(world in any_world()) {
        let MemoryMove::To { server, memory_mb } = world.asked(|s| s.decide()) else { return Ok(()) };
        let there = world.servers.iter().find(|s| s.id == server).unwrap();
        prop_assert!(server != id("srv_1") && there.standing == Standing::Active && there.last_seen == NOW);
        prop_assert!(there.takes_memory && !busy(&server, &world.moves));
        prop_assert!(!world.cancelled.iter().any(|m| m.to == server));
        let placed = world.others.iter().filter(|p| p.server == server).map(|p| p.memory_mb);
        let booked = world.moves.iter().filter(|m| m.to == server && m.phase.holds_room()).map(|m| m.memory_mb);
        let spread = world.spreads.iter().filter(|s| s.server == server).map(|s| s.memory_mb);
        let held: u64 = placed.chain(booked).chain(spread).sum();
        prop_assert!(memory_mb == 2048 && there.memory_mb.unwrap() >= held + memory_mb);
    }
}
