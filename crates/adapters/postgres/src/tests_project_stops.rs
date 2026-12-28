//! Stopping a project on Postgres (decision 1829): what a stop is, and a stop beside a booking.

use weft_domain::{AgentReport, Move, ProjectId, ProjectSlug, ServerId, Stopping, TeamId, Timestamp};
use weft_ports::{MoveStore, ProjectStore, ServerStore};
use weft_testkit::gone_projects::{booking, placement, servers};
use weft_testkit::stopping_projects;

use crate::PgStores;
use crate::tests::{fresh, run};

const NOW: Timestamp = Timestamp::from_millis(1_800_000_000_000);

async fn stop(stores: &PgStores) -> Stopping {
    stores.stop_project(&TeamId::first(), &ProjectSlug::parse("shop").unwrap(), "octocat", NOW).await.unwrap()
}

/// How many statements wait for a lock another transaction holds.
async fn waiting(stores: &PgStores) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(&stores.pool)
    .await
    .unwrap()
}

/// shop of the first team, placed on srv_1 of its three servers.
async fn shop(stores: &PgStores) -> ProjectId {
    let id = ProjectId::parse("prj_shop").unwrap();
    let team = TeamId::first();
    stores.create(weft_testkit::project_store::project(id.as_str(), team.as_str(), "shop")).await.unwrap();
    servers(stores).await;
    stores.place(placement(&id)).await.unwrap().unwrap();
    id
}

/// shop's move from srv_1 to a server that `servers` does not have.
fn to_the_new_one(shop: &ProjectId) -> Move {
    Move { to: ServerId::parse("srv_new").unwrap(), ..booking(shop) }
}

async fn new_server_calls_in(stores: &PgStores) {
    let new = ServerId::parse("srv_new").unwrap();
    let report = AgentReport::new("0.1.0", Some(4096));
    stores.seen(&new, &TeamId::first(), &report, Timestamp::from_millis(100)).await.unwrap();
}

fn asked(said: &Stopping) -> Vec<&str> {
    let Stopping::Stopped(stop) = said else { panic!("{said:?}") };
    stop.waits.iter().map(ServerId::as_str).collect()
}

/// Each a test of its own: a case of the testkit's, over a database of its own.
macro_rules! holds_to {
    ($($case:ident),+ $(,)?) => {$(
        #[test]
        fn $case() {
            run(async {
                let (stores, ()) = fresh().await;
                let stop = async |team: &TeamId, name: &ProjectSlug, by: &str, at| {
                    stores.stop_project(team, name, by, at).await.unwrap()
                };
                stopping_projects::$case(&stores, &stores, stop).await;
            });
        }
    )+};
}

holds_to!(
    asks_every_server_of_the_team_and_no_other,
    stops_no_other_project,
    moves_only_the_number_of_a_project_stopped_again,
    gives_a_stop_after_a_start_the_next_number,
    stops_the_deploy_that_was_to_start_a_project,
);

/// The booking has shop's row, and waits for the pool's lock, which the test holds. The stop waits for the booking, and
/// asks the server it moves shop to, though that one called in for the first time as the stop had begun.
#[test]
fn a_move_booked_as_a_stop_begins_is_wholly_before_it_and_its_server_is_asked() {
    run(async {
        let (stores, ()) = fresh().await;
        let id = shop(&stores).await;
        let pool = crate::pool::locked(&stores).await.unwrap();
        let books = tokio::spawn({
            let (stores, booking) = (stores.clone(), to_the_new_one(&id));
            async move { stores.book(booking).await.unwrap() }
        });
        while !books.is_finished() && waiting(&stores).await < 1 {
            tokio::task::yield_now().await;
        }
        let stops = tokio::spawn({
            let stores = stores.clone();
            async move { stop(&stores).await }
        });
        while !stops.is_finished() && waiting(&stores).await < 2 {
            tokio::task::yield_now().await;
        }
        assert!(!stops.is_finished(), "it did not wait for the booking");
        new_server_calls_in(&stores).await;
        pool.commit().await.unwrap();
        assert!(books.await.unwrap());
        assert_eq!(asked(&stops.await.unwrap()), ["srv_1", "srv_2", "srv_3", "srv_new"]);
    });
}

/// The stop has shop's row, and waits as it reads the servers, which the test holds. The booking waits for the stop.
#[test]
fn a_move_asked_for_while_a_project_is_stopped_is_booked_after_the_stop() {
    run(async {
        let (stores, ()) = fresh().await;
        let id = shop(&stores).await;
        new_server_calls_in(&stores).await;
        let mut holds = stores.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE servers IN ACCESS EXCLUSIVE MODE").execute(&mut *holds).await.unwrap();
        let stops = tokio::spawn({
            let stores = stores.clone();
            async move { stop(&stores).await }
        });
        while !stops.is_finished() && waiting(&stores).await < 1 {
            tokio::task::yield_now().await;
        }
        let books = tokio::spawn({
            let (stores, booking) = (stores.clone(), to_the_new_one(&id));
            async move { stores.book(booking).await.unwrap() }
        });
        while !books.is_finished() && waiting(&stores).await < 2 {
            tokio::task::yield_now().await;
        }
        let pool_is_free: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'advisory' AND database = \
             (SELECT oid FROM pg_database WHERE datname = current_database()))",
        )
        .fetch_one(&stores.pool)
        .await
        .unwrap();
        assert!(
            !books.is_finished() && pool_is_free,
            "the booking waits for shop's row, before the pool's lock"
        );
        holds.commit().await.unwrap();
        assert_eq!(asked(&stops.await.unwrap()), ["srv_1", "srv_2", "srv_3", "srv_new"]);
        assert!(books.await.unwrap(), "a stopped project may still be moved");
        assert!(stores.by_id(&id).await.unwrap().unwrap().stopped.is_some());
    });
}
