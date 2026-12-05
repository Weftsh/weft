//! A person stops a drain (decision 0071): the server takes apps again, the move under way off it goes on to its end,
//! and nothing more is booked off it, as `Undrain` in `specs/tla/Moves.tla`.

use super::*;

#[test]
fn a_person_stops_a_drain_and_the_move_under_way_goes_on_but_nothing_more_moves_off() {
    let world = pool();
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    let undrained = block_on(world.moving().undrain("srv_1", "octocat")).unwrap();
    assert!(undrained.was_draining);
    assert_eq!(undrained.moving.map(|m| m.id), Some(docs.clone()), "docs had begun to move");
    assert_eq!(world.standing("srv_1"), Standing::Active, "it takes apps again");
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &docs, step), "docs's move goes on");
    }
    world.step();
    assert_eq!(world.where_is("docs"), "srv_2");
    assert_eq!(world.where_is("shop"), "srv_1", "nothing more moves off srv_1");
    let moving = block_on(world.servers.moving()).unwrap();
    assert!(moving.iter().all(|m| m.id == docs), "no move booked for shop: {moving:?}");
    assert_eq!(
        world.log().last().unwrap(),
        "octocat: stopped draining srv_1 (it takes apps again, and the apps already moved stay moved; docs's \
         production still moves to srv_2, as it had begun to)"
    );
}

#[test]
fn stopping_a_drain_once_its_apps_have_moved_lets_the_server_take_apps_again() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.connected("srv_2", 4096);
    let drained = world.drain("srv_1").unwrap();
    assert_eq!(drained.apps, 0);
    let undrained = block_on(world.moving().undrain("srv_1", "octocat")).unwrap();
    assert!(undrained.was_draining);
    assert_eq!(undrained.moving, None);
    assert_eq!(world.standing("srv_1"), Standing::Active);
    assert_eq!(
        world.log().last().unwrap(),
        "octocat: stopped draining srv_1 (it takes apps again, and the apps already moved stay moved)"
    );
}

#[test]
fn stopping_a_drain_of_a_server_that_is_not_draining_changes_nothing() {
    let world = pool();
    let undrained = block_on(world.moving().undrain("srv_1", "octocat")).unwrap();
    assert!(!undrained.was_draining);
    assert_eq!(world.standing("srv_1"), Standing::Active);
    assert!(world.log().is_empty(), "nothing happened: {:?}", world.log());
    let unknown = block_on(world.moving().undrain("srv_9", "octocat")).unwrap_err();
    assert_eq!(unknown, MoveError::NotFound("srv_9".to_owned()));
}
