//! What a deploy says while a move under way holds its app: that the app moves once that is over, only where some server
//! would hold it by then (decision 2005). srv_1 has 1024 MB, 512 of them shop's.

use super::*;

const SHORT: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1024 MB";

/// A way a move holds shop where it is.
type Holds = (&'static str, fn(&mut World));

/// shop's own that forwards, for memory and for a drain, and docs' that comes and that goes.
const HOLDS: [Holds; 4] = [
    ("its own, for memory", |w| {
        w.moves.push(for_memory(a_move("shop", ("srv_9", "srv_1"), MovePhase::Started, 0), 512));
    }),
    ("its own, off a drained server", |w| {
        w.moves.push(a_move("shop", ("srv_9", "srv_1"), MovePhase::Switched, 0));
    }),
    ("one that comes", |w| w.moves.push(a_move("docs", ("srv_9", "srv_1"), MovePhase::Staged, 0))),
    ("one that goes", |w| w.leaves("docs", ("srv_1", "srv_9"), 128)),
];

fn for_memory(moved: Move, memory_mb: u64) -> Move {
    Move { cause: MoveCause::Memory, memory_mb, ..moved }
}

impl World {
    /// `project`, with `memory_mb` where it runs, has its move booked.
    fn leaves(&mut self, project: &str, (from, to): (&str, &str), memory_mb: u64) {
        self.others.push(placed(project, from, memory_mb));
        self.moves.push(Move { memory_mb, ..a_move(project, (from, to), MovePhase::Booked, 0) });
    }

    /// shop itself is on its way to srv_2, where `memory_mb` are booked for it.
    fn on_its_way_with(self, memory_mb: u64) -> Self {
        let booked = a_move("shop", ("srv_1", "srv_2"), MovePhase::Booked, 0);
        self.with(|w| w.moves.push(for_memory(booked, memory_mb)))
    }
}

fn once_over() -> String {
    format!("{SHORT}: it moves once the move under way is over")
}

fn no_room(most_free_mb: u64, server: &str) -> String {
    format!(
        "shop needs 2048 MB, and no server has that much free (the most is {most_free_mb} MB on {server}): lower its \
         memory, or connect a server"
    )
}

#[test]
fn a_deploy_waits_for_a_move_only_where_a_server_would_hold_its_app_after_it() {
    for (case, holds) in HOLDS {
        assert_eq!(world(&[("srv_2", 2048)]).with(holds).says(), once_over(), "{case}");
        assert_eq!(world(&[("srv_2", 2047)]).with(holds).says(), no_room(2047, "srv_2"), "{case}");
    }
}

/// Every other reason is said as it is with no move under way.
#[test]
fn a_deploy_says_why_the_servers_with_room_are_passed_by_also_during_a_move() {
    let passed_by: [Holds; 5] = [
        ("older agent", |w| w.server("srv_2").takes_memory = false),
        ("another processor", |w| w.server("srv_2").arch = Some(Arch::Aarch64)),
        ("a spread of it", |w| w.spreads.push(spread("shop", "srv_2"))),
        ("a cancelled move", |w| w.cancels("srv_2", 5)),
        ("no other server", |w| w.servers.truncate(1)),
    ];
    for (why, change) in passed_by {
        let free = roomy().with(change);
        for (case, holds) in HOLDS {
            assert_eq!(free.clone().with(holds).says(), free.says(), "{why}, {case}");
        }
    }
}

#[test]
fn what_a_booked_move_takes_off_a_server_is_free_there_once_it_is_over() {
    let on_its_own = |memory_mb| {
        world(&[("srv_2", 700)]).with(|w| {
            w.server("srv_1").memory_mb = Some(memory_mb);
            w.leaves("blog", ("srv_1", "srv_2"), 512);
        })
    };
    assert_eq!(on_its_own(2048).says(), once_over(), "it stays, and has the room");
    assert_eq!(on_its_own(2047).says(), no_room(188, "srv_2"), "what comes to srv_2 is held there");
    let on_another = |memory_mb| {
        world(&[("srv_2", memory_mb), ("srv_3", 700)]).with(|w| {
            w.leaves("blog", ("srv_2", "srv_3"), 512);
            w.leaves("docs", ("srv_1", "srv_3"), 128);
        })
    };
    assert_eq!(on_another(2048).says(), once_over());
    assert_eq!(on_another(2047).says(), no_room(2047, "srv_2"));
}

/// What it has booked there counts as its own.
#[test]
fn an_app_on_its_way_whose_figure_was_raised_since_is_told_if_no_server_can_hold_that() {
    let raised = |memory_mb| world(&[("srv_2", memory_mb)]).on_its_way_with(1536);
    assert_eq!(raised(2048).says(), once_over());
    assert_eq!(raised(2047).says(), no_room(2047, "srv_2"));
}

#[test]
fn an_app_on_its_way_to_its_whole_figure_is_told_so_whatever_became_of_that_server() {
    let there = "shop is moving to srv_2, which has room for its 2048 MB: the deploy starts once it is there";
    let on_its_way = roomy().on_its_way_with(2048);
    assert_eq!(on_its_way.says(), there);
    assert_eq!(on_its_way.with(|w| w.server("srv_2").standing = Standing::Draining).says(), there);
}

/// Which move holds it is still what everything but the words goes by.
#[test]
fn a_new_server_does_not_help_an_app_that_a_move_holds_also_where_no_server_has_room() {
    let full = world(&[("srv_2", 700)]);
    assert_eq!(full.asked(|short| short.new_server(Arch::X86_64)), NewServer::Helps);
    for (case, holds) in HOLDS {
        let held = full.clone().with(holds);
        assert_eq!(held.asked(|short| short.new_server(Arch::X86_64)), NewServer::NoHelp, "{case}");
    }
}
