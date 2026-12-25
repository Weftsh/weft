//! What the moves a server names with a claim, or with the renewal of a job's lease, cost: one read for sixteen as for
//! one, until a step can be taken.

use std::time::Duration;

use axum::http::{Method, header};
use serde_json::{Value, json};
use weft_application::MoveStep;
use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, ProjectId, ServerId, TeamId,
    Timestamp,
};
use weft_ports::{MoveStore as _, ServerStore as _};

use super::super::super::session_tests::send;
use super::super::super::tests::AGENT_TOKEN;
use super::super::MOST_CALLS;
use super::super::relay::{Relay, Trip, new_database, run};
use super::super::teams::plane;
use super::{ask, fifty_apps_on};
use crate::changes::HeldFor;
use crate::http::router;
use crate::state::{AppState, Postgres};

/// Fourteen moves of the first team off srv_1 onto srv_2, `mov_0` to `mov_13`, each of another app: all are over but the
/// last, which is booked.
async fn fourteen_moves(state: &AppState<Postgres>) {
    fifty_apps_on(state, "srv_1").await;
    let (team, now) = (TeamId::first(), Timestamp::from_millis(1));
    let [from, to] = ["srv_1", "srv_2"].map(|id| ServerId::parse(id).unwrap());
    let report = AgentReport::new("0.3.0", Some(65_536));
    assert!(state.servers.seen(&to, &team, &report, now).await.unwrap());
    for i in 0..14 {
        let id = MoveId::parse(&format!("mov_{i}")).unwrap();
        let booking = Move {
            id: id.clone(),
            team: team.clone(),
            project: ProjectId::parse(&format!("prj_{i}")).unwrap(),
            environment: EnvTarget::Production,
            from: from.clone(),
            to: to.clone(),
            memory_mb: 512,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(state.servers.book(booking).await.unwrap(), "{id}");
        if i < 13 {
            assert!(state.servers.advance(&id, MoveEvent::Cancel, now, Some("a test")).await.unwrap());
        }
    }
}

/// What srv_2 says with a call: that it reached `reached` in each of `moves`.
fn reaching(moves: &[&str], reached: &str) -> Vec<Value> {
    moves.iter().map(|id| json!({"id": id, "reached": reached})).collect()
}

#[tokio::test]
async fn a_server_says_again_how_far_sixteen_moves_are_in_as_many_statements_as_for_one() {
    let relay = Relay::to(&new_database("claim_moves").await).await;
    let state = plane(&relay.url).await;
    fourteen_moves(&state).await;
    let app = router(state.clone());
    let bearer = format!("Bearer {AGENT_TOKEN}");
    let kept = state.servers.shares().kept();
    let asked = async |path: &str, moves: Vec<Value>| {
        for _ in 0..MOST_CALLS {
            relay.take();
            let hello = json!({"server": "srv_2", "moves": moves});
            let headers = [(header::AUTHORIZATION, bearer.as_str())];
            // A renewal takes them whether the lease is still the server's or not.
            send(&app, Method::POST, path, &headers, Some(hello)).await;
            // A lost job's transaction is rolled back only as its connection is given back: that is this call's still.
            relay.all_given_back(kept).await;
            let made = relay.take();
            if !made.prepares() {
                return made.trips;
            }
        }
        panic!("still prepares a statement after {MOST_CALLS} times");
    };
    let of_a_move = |trip: &Trip| matches!(trip, Trip::Ran(words) if words.contains(" FROM moves "));
    let over: Vec<String> = (0..13).map(|i| format!("mov_{i}")).collect();
    let mut sixteen = vec!["mov_13", "mov_none", "mov_nor_this"];
    sixteen.extend(over.iter().map(String::as_str));
    let under_way = MoveId::parse("mov_13").unwrap();
    for (event, reached, why) in [
        (None, "running", "it comes too early"),
        (Some(MoveEvent::Stage), "staged", "it was taken already"),
        (Some(MoveEvent::Switch), "staged", "the move has gone past it"),
    ] {
        if let Some(event) = event {
            let now = Timestamp::from_millis(2);
            assert!(state.servers.advance(&under_way, event, now, None).await.unwrap());
        }
        for path in ["/v1/agent/claim", "/v1/agent/jobs/job_lost/renew"] {
            let none = asked(path, Vec::new()).await;
            let one = asked(path, reaching(&sixteen[..1], reached)).await;
            assert!(!none.iter().any(of_a_move), "{path}: {none:?}");
            let (read, besides): (Vec<_>, Vec<_>) = one.iter().cloned().partition(of_a_move);
            assert_eq!(read.len(), 1, "{path}, {why}: {one:?}");
            assert_eq!(besides, none, "{path}, {why}: no transaction, and no lock");
            assert_eq!(asked(path, reaching(&sixteen, reached)).await, one, "{path}, {why}");
        }
    }
}

#[tokio::test]
async fn a_claim_takes_every_step_that_can_be_taken_and_passes_over_the_rest() {
    let database = new_database("claim_steps").await;
    let state = plane(&database).await;
    fourteen_moves(&state).await;
    // No two are booked onto one server at once: it is said here, so that one call has two to take.
    run(&database, "UPDATE moves SET phase = 'booked' WHERE id IN ('mov_11', 'mov_12')").await;
    let app = router(state.clone());
    let mut moves = reaching(&["mov_11", "not an id", "mov_none", "mov_0", "mov_12"], "staged");
    moves.extend(reaching(&["mov_13"], "teleported"));
    moves.extend(reaching(&["mov_13"; 10], "stopped"));
    moves.extend(reaching(&["mov_13"], "staged"));
    let claim = || ask(&app, "/v1/agent/claim", json!({"server": "srv_2", "moves": moves}));
    let (team, other) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    let heard = state.changes.hold(&team, &other, HeldFor::Work, Duration::from_secs(20));
    assert_eq!(claim().await, json!({}));
    let heard = heard.again(None).await;
    assert!(heard.is_some(), "the team's held claims look again");
    let phase = async |id: &str| {
        let found = state.servers.find_move(&MoveId::parse(id).unwrap()).await.unwrap();
        found.unwrap().phase
    };
    let phases = [phase("mov_0").await, phase("mov_11").await, phase("mov_12").await, phase("mov_13").await];
    use MovePhase::{Booked, Cancelled, Staged};
    assert_eq!(phases, [Cancelled, Staged, Staged, Booked], "what comes after the sixteenth is passed over");

    let heard = state.changes.hold(&team, &other, HeldFor::Work, Duration::from_millis(100));
    assert_eq!(claim().await, json!({}));
    assert!(heard.again(None).await.is_none(), "said again, it changes nothing");
}

/// `specs/tla/Moves.tla`: a step is taken only as the store finds the move under its lock, whatever was read before
/// (`MovesMC.must-fail-unfenced.cfg` is a switch that does not look again).
#[tokio::test]
async fn a_step_that_two_calls_say_at_the_same_moment_is_taken_once() {
    let database = new_database("claim_step_twice").await;
    let state = plane(&database).await;
    fourteen_moves(&state).await;
    run(&database, "UPDATE moves SET phase = 'staged'").await;
    let (team, leaving) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    for i in 0..14 {
        let said = [(MoveId::parse(&format!("mov_{i}")).unwrap(), MoveStep::Stopped)];
        let moving = state.moving(&team);
        let (one, other) = tokio::join!(moving.reported(&leaving, &said), moving.reported(&leaving, &said));
        assert_ne!(one.unwrap(), other.unwrap(), "mov_{i}");
        let found = state.servers.find_move(&said[0].0).await.unwrap().unwrap();
        assert_eq!(found.phase, MovePhase::Switched);
    }
}
