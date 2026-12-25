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

#[test]
fn what_a_server_says_of_many_moves_is_taken_as_what_it_says_of_each() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let none = MoveId::parse("mov_9").unwrap();
    let says = |moving: &Moving<'_, _, _, _, _, _, _>, by: &str, said: &[(&MoveId, MoveStep)]| {
        let said: Vec<_> = said.iter().map(|(id, step)| ((*id).clone(), step.clone())).collect();
        block_on(moving.reported(&server(by), &said)).unwrap()
    };
    let theirs = TeamId::parse("team_b").unwrap();
    let elsewhere = Moving { team: &theirs, ..world.moving() };
    assert!(!says(&elsewhere, "srv_2", &[(&docs, MoveStep::Staged)]), "another team's");
    assert!(!says(&world.moving(), "srv_1", &[(&docs, MoveStep::Staged)]), "the target stages it");
    assert!(!says(&world.moving(), "srv_1", &[(&docs, MoveStep::Stopped)]), "too early");
    assert!(!says(&world.moving(), "srv_2", &[(&none, MoveStep::Staged)]), "no such move");
    assert!(!says(&world.moving(), "srv_2", &[]));
    assert_eq!(world.phase(&docs), MovePhase::Booked);

    assert!(says(&world.moving(), "srv_2", &[(&none, MoveStep::Staged), (&docs, MoveStep::Staged)]));
    assert_eq!(world.phase(&docs), MovePhase::Staged);
    assert!(!says(&world.moving(), "srv_2", &[(&docs, MoveStep::Staged)]), "once");
    assert!(says(&world.moving(), "srv_2", &[(&docs, MoveStep::Failed("no".to_owned()))]));
    assert_eq!(world.phase(&docs), MovePhase::Cancelled);
    assert!(!says(&world.moving(), "srv_1", &[(&docs, MoveStep::Stopped)]), "it is over");
}

/// `specs/tla/Moves.tla`: two calls that both read the move before either took the step (`MovesMC.must-fail-unfenced.cfg`
/// is a switch that goes by what was read).
#[test]
fn a_step_judged_by_an_old_reading_is_taken_only_as_the_move_is_now() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(world.report("srv_2", &docs, MoveStep::Staged));
    let read = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    let stops = || block_on(world.moving().take_step(&read, &server("srv_1"), &MoveStep::Stopped)).unwrap();
    assert!(stops());
    assert!(!stops(), "the other call took it");
    assert_eq!(world.where_is("docs"), "srv_2");
}
