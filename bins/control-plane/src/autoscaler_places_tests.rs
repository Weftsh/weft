//! A look that waits for one of the places the loops share (decision 1288).

use super::*;

/// Every place is held for ten seconds as the look at `team_a` begins with old rows, and a person drains its server
/// meanwhile.
#[tokio::test]
async fn a_look_that_waits_ten_seconds_for_a_place_reads_once_and_goes_by_a_drain_made_meanwhile() {
    let world = World::new().await;
    let [team, _] = world.teams.clone();
    let made = world.made(&team).await;
    let rows = team_rows(&world.state, &team, true).await.unwrap();
    world.clock.advance(weft_application::OLD_AFTER);
    let shared = &world.state.database.loop_places;
    let all = u32::try_from(shared.most()).unwrap();
    let held = shared.themselves().acquire_many_owned(all).await.unwrap();
    let before = world.state.clouds.looks();
    let looks = tokio::spawn({
        let (state, team, places) = (world.state.clone(), team.clone(), shared.in_a_row());
        async move { in_places(&places, look(&state, &team, true, &rows)).await.unwrap() }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!looks.is_finished() && world.state.clouds.looks() == before, "it did not wait");
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(world.state.servers.stand(&made, active, draining, false).await.unwrap());
    world.clock.advance(Duration::from_secs(10));
    drop(held);
    let looked = looks.await.unwrap();
    let wrote: Vec<_> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
    assert_eq!((wrote, looked.failed.len()), (vec![&*format!("destroyed {made} in hetzner")], 0));
    assert_eq!(world.state.clouds.looks() - before, 1);
    assert_eq!(shared.free(), shared.most());
}
