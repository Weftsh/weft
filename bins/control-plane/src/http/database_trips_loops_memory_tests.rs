//! What a turn of the moves loop reads for a team with an app that has less memory than its project says (decision 0257),
//! none of whose deploys waits.

use std::sync::atomic::Ordering;

use super::passes::World;
use super::{new_database, run, teams};

/// What a pass over the moves makes, one of whose two teams has its turn, for spreads whose names have not left yet, and
/// too little memory or not.
async fn a_pass_with_a_turn(short: bool) -> usize {
    let url = new_database(&format!("moves_turn_{short}")).await;
    let world = World::on(&url, 2, 1).await;
    teams::spread(&world.state, teams::PROJECT).await;
    world.state.names_published.store(true, Ordering::Relaxed);
    run(&url, "UPDATE spreads SET phase = 'leaving'").await;
    run(&url, "DELETE FROM jobs").await;
    run(&url, "UPDATE servers SET takes_memory = true").await;
    if short {
        run(&url, "UPDATE projects SET memory_production_mb = 2048 WHERE team = 'team_octocat'").await;
    }
    let turns = crate::moving::step_every_team(&world.state).await;
    assert!(matches!(&turns[..], [(_, Ok(false))]), "{turns:?}");
    world.count("moves").await.trips.len()
}

#[tokio::test]
async fn a_turn_of_a_team_no_deploy_of_which_waits_reads_nothing_more_than_what_waits() {
    let (enough, short) = tokio::join!(a_pass_with_a_turn(false), a_pass_with_a_turn(true));
    assert_eq!(short, enough + 2, "the look at every team asks what waits, and the turn does");
}
