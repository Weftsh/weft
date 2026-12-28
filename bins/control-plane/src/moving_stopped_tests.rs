//! What is asked again at a team's turn, of an app put back or started since the look, and what the loops leave as it
//! is of one that is stopped.

use std::sync::Arc;

use weft_ports::UptimeProbe;

use super::*;
use crate::fixtures::stop;

/// `UnroutedMovesMC.must-fail-again.cfg`, with a look as old as the pass is long: the look says only who takes a turn.
#[tokio::test]
async fn an_app_put_back_between_the_look_and_its_teams_turn_keeps_its_move() {
    let moves = Some((0, 0, 0, None, None));
    let state = plane(&(vec![STANDS; 6], vec![Runs { moves, down: true, ..runs() }], true)).await;
    let project = ProjectId::parse("prj_app-0").unwrap();
    assert_eq!(look(&state, true).await.unwrap().due, BTreeSet::from([team("team_0")]));
    state.reports.put_back_once_read(&project);
    let turns = step_every_team(&state).await;
    assert_eq!(state.reports.takedown_of(&project).await.unwrap(), None, "the look came first");
    assert_eq!(turns, [(team("team_0"), Ok(false))]);
    let moves: Vec<MovePhase> = state.servers.moving().await.unwrap().iter().map(|m| m.phase).collect();
    assert_eq!(moves, [MovePhase::Booked]);
}

/// The same of an app its team stopped, which the look hands on to the turn.
#[tokio::test]
async fn an_app_started_between_the_look_and_its_teams_turn_keeps_its_move() {
    let moves = Some((0, 0, 0, None, None));
    let state = plane(&(vec![STANDS; 6], vec![Runs { moves, stopped: true, ..runs() }], true)).await;
    let (ours, project) = (team("team_0"), ProjectId::parse("prj_app-0").unwrap());
    let looked = look(&state, true).await.unwrap();
    assert_eq!((&looked.due, &looked.stopped), (&[ours.clone()].into(), &Some([project.clone()].into())));
    let turn = async || {
        let found = (&[][..], looked.stopped.as_ref());
        let (changed, _) = step_team(&state, &ours, true, LedBy::Anything, found).await.unwrap();
        let moves = state.servers.moving().await.unwrap();
        (changed, moves.iter().map(|m| m.phase).collect::<Vec<_>>())
    };
    assert!(state.projects.start(&project).await.unwrap());
    assert_eq!(turn().await, (false, vec![MovePhase::Booked]), "its agents take it from here");
    stop(&state, &state.projects.by_id(&project).await.unwrap().unwrap()).await;
    assert_eq!(turn().await, (true, vec![]), "and the loop does while it is stopped");
}

/// `UnroutedMovesMC.must-fail-stopped.cfg`, reached by a look that failed: no agent sees the move, so a turn that knows
/// nothing of what is stopped asks for itself.
#[tokio::test]
async fn where_the_look_cannot_tell_what_is_stopped_the_move_of_a_stopped_app_still_ends() {
    let moves = Some((0, 0, 0, None, None));
    let state = plane(&(vec![STANDS; 6], vec![Runs { moves, stopped: true, ..runs() }], true)).await;
    let ours = team("team_0");
    state.projects.fail(true);
    let looked = look(&state, true).await.unwrap();
    assert_eq!((&looked.due, &looked.stopped), (&[ours.clone()].into(), &None));
    state.projects.fail(false);
    let found = (&[][..], looked.stopped.as_ref());
    let (changed, _) = step_team(&state, &ours, true, LedBy::Anything, found).await.unwrap();
    let left: Vec<MovePhase> = state.servers.moving().await.unwrap().iter().map(|m| m.phase).collect();
    assert_eq!((changed, left), (true, vec![]));
}

#[derive(Debug)]
struct Down;

impl UptimeProbe for Down {
    async fn check(&self, _: &str) -> weft_domain::Found {
        weft_domain::Found::Answered { status: 503, took_ms: 7 }
    }
}

/// So that a start never fails for want of room.
#[tokio::test]
async fn a_stopped_app_keeps_its_place_and_its_memory_through_every_loop_that_moves_apps() {
    let state = plane(&(vec![STANDS; 6], vec![Runs { spread: Some((1, None)), ..runs() }], true)).await;
    let placed = state.servers.placements().await.unwrap();
    assert_eq!(placed.len(), 1);
    stop(&state, &state.projects.by_id(&placed[0].project).await.unwrap().unwrap()).await;
    for _ in 0..2 {
        for (_, stepped) in step_every_team(&state).await {
            stepped.unwrap();
        }
        crate::autoscaler::autoscale_every_team(&state).await;
        let long_ago = Timestamp::from_millis(0);
        crate::failover::fail_over_every_failed_server(&state, &Down, long_ago).await.unwrap();
        assert!(crate::uptime::check_every_production(&state, &Arc::new(Down)).await.is_empty());
    }
    assert_eq!(state.servers.placements().await.unwrap(), placed);
    let spreads = state.servers.spreads().await.unwrap();
    assert!(spreads.iter().all(|spread| spread.phase == SpreadPhase::Leaving), "{spreads:?}");
}
