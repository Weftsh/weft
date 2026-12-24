//! Whose report of a move's step counts: only the server's that step is for, and only within its team.

use super::*;

#[test]
fn a_report_counts_only_from_the_server_its_step_is_for() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(!world.report("srv_1", &docs, MoveStep::Staged), "the target stages it");
    assert!(!world.report("srv_3", &docs, MoveStep::Staged), "srv_3 has nothing to do with it");
    assert!(!world.report("srv_2", &MoveId::parse("mov_9").unwrap(), MoveStep::Staged), "no such move");
    assert!(world.report("srv_2", &docs, MoveStep::Staged));
    assert!(!world.report("srv_2", &docs, MoveStep::Stopped), "the server it leaves hands it over");
    assert!(!world.report("srv_3", &docs, MoveStep::Failed("no".to_owned())));
    assert_eq!(world.where_is("docs"), "srv_1");
    assert!(world.report("srv_1", &docs, MoveStep::Stopped));
    assert!(!world.report("srv_1", &docs, MoveStep::Stopped), "once");
}

#[test]
fn a_move_of_another_team_is_not_this_teams_to_take() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let theirs = TeamId::parse("team_b").unwrap();
    let elsewhere = Moving { team: &theirs, ..world.moving() };
    assert!(!block_on(elsewhere.report(&server("srv_2"), &docs, MoveStep::Staged)).unwrap());
    assert_eq!(world.phase(&docs), MovePhase::Booked);
}
