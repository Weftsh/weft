//! What a server that Weft would add does for an app short of memory, for each answer of the rule.

use super::*;

/// A line of the rule: what makes it true of srv_1's shop beside srv_2, which has room, and what it is.
type Line<'a> = (&'a str, fn(&mut World), Stays);

impl World {
    /// By a new server on x86-64, as each cloud makes them.
    fn by_a_new_one(&self) -> NewServer {
        self.asked(|short| short.new_server(Arch::X86_64))
    }
}

/// For each line: that the rule gives it, and what a new server does then.
fn does(lines: &[Line], expected: &NewServer) {
    for (case, change, why) in lines {
        let world = roomy().with(change);
        world.stays(why.clone());
        assert_eq!(&world.by_a_new_one(), expected, "{case}");
    }
}

/// Each reason a new server helps against, on two x86 servers.
fn helped() -> [Line<'static>; 5] {
    [
        (
            "no room",
            |w| w.server("srv_2").memory_mb = Some(700),
            Stays::NoRoom { most_free_mb: 700, server: id("srv_2") },
        ),
        ("no other server", |w| w.servers.truncate(1), Stays::NoOtherServer),
        ("older agents", |w| w.server("srv_2").takes_memory = false, Stays::OlderAgents(vec![id("srv_2")])),
        ("a spread of it", |w| w.spreads.push(spread("shop", "srv_2")), Stays::RunsSpread(vec![id("srv_2")])),
        (
            "the only server with room is ARM",
            |w| w.server("srv_2").arch = Some(Arch::Aarch64),
            Stays::OtherProcessor(vec![id("srv_2")]),
        ),
    ]
}

#[test]
fn an_app_with_a_server_to_go_to_has_that_one() {
    assert_eq!(roomy().by_a_new_one(), NewServer::HasOne(id("srv_2")));
    let busy = roomy().with(|w| w.moves.push(a_move("docs", ("srv_2", "srv_4"), MovePhase::Switched, 0)));
    busy.stays(Stays::AwaitsMove { server: id("srv_2") });
    assert_eq!(busy.by_a_new_one(), NewServer::HasOne(id("srv_2")), "once that move is over");
}

#[test]
fn a_new_server_helps_where_the_others_have_no_room_or_will_not_do() {
    does(&helped(), &NewServer::Helps);
}

#[test]
fn a_new_server_does_not_help_an_app_known_to_run_on_another_kind_of_processor() {
    for (case, change, why) in helped() {
        let beside = if matches!(why, Stays::OtherProcessor(_)) { Arch::X86_64 } else { Arch::Aarch64 };
        let arm = roomy().with(change).with(|w| {
            w.servers.iter_mut().for_each(|s| s.arch = Some(beside));
            w.server("srv_1").arch = Some(Arch::Aarch64);
        });
        arm.stays(why);
        assert_eq!(arm.by_a_new_one(), NewServer::NoHelp, "{case}");
        assert_eq!(arm.asked(|short| short.new_server(Arch::Aarch64)), NewServer::Helps, "{case}");
    }
    let unsaid = world(&[]).with(|w| w.server("srv_1").arch = None);
    assert_eq!(unsaid.by_a_new_one(), NewServer::Helps, "its kind is not known to be another");
}

#[test]
fn a_new_server_does_not_help_an_app_whose_move_was_cancelled_for_this_deploy() {
    let cancels: fn(&mut World) = |w| w.cancels("srv_2", 5);
    does(&[("srv_2 has room still", cancels, cancelled("srv_2"))], &NewServer::NoHelp);
    // The rule names no cancelled move of a server that is gone, or has no room by now.
    for (case, change, why) in helped() {
        let world = roomy().with(change).with(|w| w.cancels("srv_9", 5));
        world.stays(why);
        assert_eq!(world.by_a_new_one(), NewServer::NoHelp, "{case}, and srv_9 is gone");
    }
}

#[test]
fn a_new_server_does_not_help_an_app_that_stays_whatever_the_servers_are() {
    let lines: [Line; 4] = [
        ("taken down", |w| w.taken_down = true, Stays::TakenDown),
        ("pinned", |w| w.pinned_by = vec![domain("shop.example")], Stays::Pinned(domain("shop.example"))),
        ("a folder", |w| w.only_build_here = Some(true), Stays::OnlyBuildHere),
        ("a folder, perhaps", |w| w.only_build_here = None, Stays::BuildUnknown),
    ];
    does(&lines, &NewServer::NoHelp);
    assert!(lines.iter().all(|(_, _, why)| why.whatever_the_servers()));
    assert!(!helped().iter().any(|(_, _, why)| why.whatever_the_servers()));
}

#[test]
fn a_new_server_does_not_help_an_app_that_its_own_server_or_move_holds_up() {
    let own = Stays::Moving { to: id("srv_3"), cause: MoveCause::Drain, memory_mb: 512 };
    let lines: [Line; 3] = [
        ("drains", |w| w.server("srv_1").standing = Standing::Draining, Stays::Draining),
        ("moves", |w| w.moves.push(a_move("shop", ("srv_1", "srv_3"), MovePhase::Staged, 0)), own),
        (
            "its server is in another's move",
            |w| w.moves.push(a_move("docs", ("srv_4", "srv_1"), MovePhase::Staged, 0)),
            Stays::AwaitsMove { server: id("srv_1") },
        ),
    ];
    does(&lines, &NewServer::NoHelp);
    assert!(!lines.iter().any(|(_, _, why)| why.whatever_the_servers()));
}
