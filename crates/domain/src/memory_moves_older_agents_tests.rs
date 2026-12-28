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
    older.clone().with(|w| arm(w, "srv_2")).stays(Stays::OtherProcessor(vec![id("srv_2")]));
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
    both.stays(Stays::OlderAgents(vec![id("srv_2"), id("srv_3")]));
    for no_help in [arm, spreads] {
        both.clone().with(|w| no_help(w, "srv_2")).stays(Stays::OlderAgents(vec![id("srv_3")]));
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
        one.stays(Stays::OlderAgents(vec![id("srv_2")]));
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
