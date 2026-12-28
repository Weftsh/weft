//! A server with room and an older agent is one to update only where nothing else keeps the app away from it.

use super::*;

fn older(w: &mut World, server: &str) {
    w.server(server).takes_memory = false;
}

fn arm(w: &mut World, server: &str) {
    w.server(server).arch = Some(Arch::Aarch64);
}

fn spreads(w: &mut World, server: &str) {
    w.spreads.push(spread("shop", server));
}

#[test]
fn an_older_one_that_an_update_would_not_help_counts_for_what_else_keeps_the_app_away() {
    let older = roomy().with(|w| older(w, "srv_2"));
    older.clone().with(|w| arm(w, "srv_2")).stays(Stays::OtherProcessor(only(&["srv_2"])));
    let running_a_part = older.with(|w| spreads(w, "srv_2"));
    running_a_part.stays(Stays::RunsSpread(vec![id("srv_2")]));
    running_a_part.with(|w| w.server("srv_2").arch = None).stays(Stays::RunsSpread(vec![id("srv_2")]));
}

#[test]
fn only_the_one_that_an_update_would_help_is_named_beside_one_that_it_would_not() {
    let both = world(&[("srv_2", 8192), ("srv_3", 4096)]).with(|w| {
        older(w, "srv_2");
        older(w, "srv_3");
    });
    both.stays(Stays::OlderAgents(only(&["srv_2", "srv_3"])));
    for no_help in [arm, spreads] {
        both.clone().with(|w| no_help(w, "srv_2")).stays(Stays::OlderAgents(some(&["srv_3"])));
    }
}

fn three_with_room() -> World {
    world(&[("srv_2", 4096), ("srv_3", 4096), ("srv_4", 4096)])
}

/// The other server with that much free is in the list of servers they see, so the one it names is not "the only" one.
#[test]
fn an_older_one_beside_another_with_room_is_not_said_to_be_the_only_one() {
    let two = three_with_room().with(|w| {
        ["srv_2", "srv_3", "srv_4"].iter().for_each(|s| older(w, s));
        arm(w, "srv_2");
    });
    let one = two.clone().with(|w| spreads(w, "srv_4"));
    assert_eq!(
        one.says(),
        "shop needs 2048 MB, and srv_3, which has that much free, has an agent from before an app could have its own \
         memory: update that agent, lower shop's memory, or connect a server"
    );
    assert_eq!(
        two.says(),
        "shop needs 2048 MB, and srv_3 and srv_4, which have that much free, have agents from before an app could have \
         its own memory: update one of them, lower shop's memory, or connect a server"
    );
}

/// srv_3 runs a part of it, so it has room and is not named.
#[test]
fn one_of_another_processor_beside_another_with_room_is_not_said_to_be_the_only_one() {
    let two = three_with_room().with(|w| {
        arm(w, "srv_2");
        arm(w, "srv_4");
        spreads(w, "srv_3");
    });
    let one = two.clone().with(|w| w.server("srv_4").memory_mb = Some(1024));
    assert_eq!(
        one.says(),
        "shop needs 2048 MB, and srv_2, which has that much free, has another kind of processor than srv_1, so what \
         runs now may not run there: lower its memory, or connect a server"
    );
    assert_eq!(
        two.says(),
        "shop needs 2048 MB, and srv_2 and srv_4, which have that much free, have another kind of processor than \
         srv_1, so what runs now may not run there: lower its memory, or connect a server"
    );
}

/// One without the room, or that does not take the app, is not another one with that much free.
#[test]
fn one_beside_servers_that_have_no_room_or_do_not_take_the_app_is_the_only_one() {
    let changes: [fn(&mut World); 4] = [
        |w| w.server("srv_2").memory_mb = Some(2047),
        |w| w.server("srv_2").standing = Standing::Draining,
        |w| w.server("srv_2").labels = ServerLabel::parse_set("preview").unwrap(),
        |w| w.server("srv_2").team = TeamId::parse("team_other").unwrap(),
    ];
    for change in changes {
        let said = world(&[("srv_2", 4096), ("srv_3", 4096)])
            .with(|w| older(w, "srv_3"))
            .with(|w| arm(w, "srv_2"))
            .with(change)
            .says();
        assert!(said.contains("the only server with that much free, srv_3, has an agent"), "{said}");
    }
}

#[test]
fn an_older_one_whose_processor_is_not_known_counts_as_the_same() {
    for unknown in ["srv_1", "srv_2"] {
        let one = roomy().with(|w| {
            older(w, "srv_2");
            arm(w, "srv_2");
            w.server(unknown).arch = None;
        });
        one.stays(Stays::OlderAgents(only(&["srv_2"])));
    }
}

#[test]
fn a_cancelled_move_and_one_to_wait_for_still_come_first() {
    let no_help = world(&[("srv_2", 4096), ("srv_3", 4096)]).with(|w| {
        older(w, "srv_2");
        arm(w, "srv_2");
    });
    no_help.clone().with(|w| w.cancels("srv_3", 5)).stays(cancelled("srv_3"));
    let busy = a_move("docs", ("srv_3", "srv_4"), MovePhase::Switched, 0);
    no_help.with(|w| w.moves.push(busy)).stays(Stays::AwaitsMove { server: id("srv_3") });
}
