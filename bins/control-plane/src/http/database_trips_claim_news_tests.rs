//! A claim whose team changes while it waits for its first place goes before the claims of teams where nothing did
//! (decision 1532, `specs/tla/ClaimPlaces.tla`), and keeps none of them waiting for good.

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use tokio::task::{JoinSet, yield_now};
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};
use weft_testkit::time_that_ran::Limit;

use super::super::session_tests::send;
use super::claim_places::{SOON, fewest, idle_teams};
use super::relay::new_database;
use super::teams::plane_sharing;
use crate::http::router;
use crate::state::{AppState, Postgres};

const CLAIMS: [&str; 2] = ["/v1/agent/claim", "/v1/agent/deliveries/claim"];

fn team(login: &str) -> TeamId {
    TeamId::parse(&format!("team_{login}")).unwrap()
}

/// A claim at `path` of `login`'s server with that number, answered at once where there is nothing for it: whose it was.
async fn claim(state: AppState<Postgres>, login: &'static str, number: usize, path: &str) -> &'static str {
    let server = ServerId::parse(&format!("srv_{login}_{number}")).unwrap();
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&team(login), &server);
    let (key, said) = (format!("Bearer {key}"), json!({"server": server.as_str(), "most": 4}));
    let sent = send(&router(state), Method::POST, path, &[(header::AUTHORIZATION, &key)], Some(said)).await;
    assert_eq!(sent.status, StatusCode::OK, "{path}: {}", String::from_utf8_lossy(&sent.body));
    login
}

/// Until `count` of `login`'s claims wait for their turn at a first place.
async fn until_in_line(state: &AppState<Postgres>, login: &str, count: usize) {
    let all = async {
        while state.changes.in_line(&team(login)) != count {
            yield_now().await;
        }
    };
    Limit::of(SOON).wait_for(all).await.unwrap_or_else(|_| panic!("not {count} of {login}'s wait"));
}

/// One of `hubot`'s is in line for the one place already as the change is made, and goes first.
#[tokio::test]
async fn a_claim_whose_team_changes_while_it_waits_goes_before_those_of_a_team_where_nothing_did() {
    let database = new_database("claims_news").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 4).await;
    for path in CLAIMS {
        let taken = state.database.claim_places.free.acquire().await.unwrap();
        let mut claims = JoinSet::new();
        for number in 0..4 {
            claims.spawn(claim(state.clone(), "hubot", number, path));
        }
        until_in_line(&state, "hubot", 3).await;
        claims.spawn(claim(state.clone(), "octocat", 0, path));
        until_in_line(&state, "octocat", 1).await;
        state.changes.announce(Some(&team("octocat"))).await;
        drop(taken);
        let mut answered = Vec::new();
        while let Some(whose) =
            Limit::of(SOON).wait_for(claims.join_next()).await.expect("a claim was not answered")
        {
            answered.push(whose.unwrap());
        }
        assert_eq!(answered, ["hubot", "octocat", "hubot", "hubot", "hubot"], "{path}");
    }
}

/// Each of `octocat`'s claims is made again as it is answered, and the team changes each time.
#[tokio::test]
async fn a_team_that_changes_all_the_time_keeps_no_other_teams_claim_waiting() {
    let database = new_database("claims_all_news").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 4).await;
    let taken = state.database.claim_places.free.acquire().await.unwrap();
    let mut busy = JoinSet::new();
    for number in 0..4 {
        for path in CLAIMS {
            let state = state.clone();
            busy.spawn(async move {
                loop {
                    claim(state.clone(), "octocat", number, path).await;
                    state.changes.announce(Some(&team("octocat"))).await;
                }
            });
        }
    }
    until_in_line(&state, "octocat", 7).await;
    state.changes.announce(Some(&team("octocat"))).await;
    let [work, deliveries] = CLAIMS.map(|path| claim(state.clone(), "hubot", 0, path));
    let others = async { tokio::join!(work, deliveries) };
    drop(taken);
    let limit = Limit::of(SOON);
    tokio::select! {
        ended = busy.join_next() => panic!("a claim failed: {ended:?}"),
        answered = limit.wait_for(others) => { answered.expect("the other team's claims wait still"); }
    }
}
