//! `servers.list` on a real Postgres, where one statement reads what the stores in memory are asked for one by one
//! (decision 0265): the same answer, byte for byte, for each of two teams with a row of every kind.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use weft_adapter_fakes::ManualClock;
use weft_domain::TeamId;

use super::super::server_list_teams_tests::{NOW, Team, expected};
use super::super::{router, tests};
use super::relay::{new_database, run};
use super::teams::{self, plane};
use super::{count, verdict};
use crate::state::{AppState, Postgres};

/// A control plane that knows and is set up as the one of the test in memory is.
async fn as_in_memory(url: &str) -> (AppState<Postgres>, Router) {
    let mut state = plane(url).await;
    state.clock = Arc::new(ManualClock::at(NOW.as_millis()));
    state.release_version = tests::state().release_version.clone();
    state.names_published.store(false, Ordering::Relaxed);
    let app = router(state.clone());
    (state, app)
}

#[tokio::test]
async fn postgres_lists_each_of_two_teams_as_the_stores_in_memory_do_and_neither_the_others() {
    let (state, app) = as_in_memory(&new_database("servers_two").await).await;
    let octocat = Team::of(&state, &app, "octocat").await;
    assert_eq!(octocat.listed(&app).await, expected("octocat"), "alone");
    let hubot = Team::of(&state, &app, "hubot").await;
    assert_eq!(octocat.listed(&app).await, expected("octocat"));
    assert_eq!(hubot.listed(&app).await, expected("hubot"));
}

/// One statement fails as a whole, so what may fail apart from the rest is asked apart.
#[tokio::test]
async fn a_list_whose_cloud_accounts_cannot_be_read_is_shown_without_the_servers_made_in_them() {
    let url = new_database("servers_no_clouds").await;
    let (state, app) = as_in_memory(&url).await;
    let octocat = Team::of(&state, &app, "octocat").await;
    run(&url, "ALTER TABLE team_cloud_accounts RENAME TO kept_elsewhere").await;
    let ids = |listed: &str| -> Vec<String> {
        let servers: Vec<serde_json::Value> = serde_json::from_str(listed).unwrap();
        servers.iter().map(|server| server["id"].as_str().unwrap().to_owned()).collect()
    };
    let mut rest = ids(&expected("octocat"));
    rest.retain(|id| !["srv_octocat_born", "srv_octocat_made"].contains(&id.as_str()));
    assert_eq!(rest.len(), 8);
    assert_eq!(ids(&octocat.listed(&app).await), rest);
}

/// The sign-in check, and two.
const TRIPS: usize = 3;

#[tokio::test]
async fn fifty_moves_and_forwarded_domains_are_listed_in_as_many_trips_as_one() {
    let mut wrong = String::new();
    for size in [1, 50] {
        let url = new_database(&format!("servers_moved_{size}")).await;
        let state = plane(&url).await;
        let jar = teams::two_teams(&state, size).await;
        teams::moved(&state, size).await;
        let read = crate::http::server_list::views(&state, &TeamId::parse("team_octocat").unwrap()).await;
        let listed = read.unwrap_or_else(|_| panic!("the list of a team of {size}"));
        let forwarding = listed.iter().filter(|server| !server.forwards.is_empty()).count();
        let moving: usize = listed.iter().map(|server| server.moving.len()).sum();
        assert_eq!((listed.len(), forwarding, moving), (2 * size, size.div_ceil(2), size / 2 * 2));
        let (_, made) = count(&url, &jar, "servers.list").await;
        wrong.extend(verdict(&format!("servers.list of a team of {size}, all moved"), TRIPS, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}
