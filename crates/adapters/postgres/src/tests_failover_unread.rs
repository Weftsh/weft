//! What a later release left of a failed server's moves and spreads, once an operator went back to this one: a move with a
//! cause, or a spread with a phase, that nobody here can read, which no fake can hold. It ends with the server, never
//! before, and what reads or touches healthy servers alone stays.

use weft_domain::{Spread, SpreadPhase, Standing};
use weft_ports::SpreadStore;

use super::*;

const WHY: &str = "srv_1 failed: its agent is quiet";

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// srv_1, whose agent last called at 10, before the cutoff of 50; srv_2 and srv_3, which call.
async fn servers() -> PgStores {
    let (stores, ()) = fresh().await;
    for (id, ms) in [("srv_1", 10), ("srv_2", 100), ("srv_3", 100)] {
        calls(&stores, id, ms, 4096).await;
    }
    stores
}

fn booking(id: &str, project: &str, from: &str, to: &str) -> Move {
    Move {
        id: MoveId::parse(id).unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        from: server(from),
        to: server(to),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at(5),
        changed_at: at(5),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// A spread of `project` on `on`, in the phase `phase`, which may be one of a later release.
async fn spread_in(stores: &PgStores, project: &str, on: &str, phase: &'static str) {
    let spread = "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES ($1, $2, $3, 512, $4, 5)";
    let team = TeamId::first();
    let made = sqlx::query(spread).bind(team.as_str()).bind(project).bind(on).bind(phase);
    made.execute(&stores.pool).await.unwrap();
}

/// Gives `id` the cause of a later release.
async fn unread(stores: &PgStores, id: &str) {
    let later = sqlx::query("UPDATE moves SET cause = 'tidying' WHERE id = $1").bind(id);
    assert_eq!(later.execute(&stores.pool).await.unwrap().rows_affected(), 1);
}

/// Every move as its row has it, readable or not: its id, phase, when it changed and why.
async fn moves(stores: &PgStores) -> Vec<(String, String, i64, Option<String>)> {
    let all = sqlx::query_as("SELECT id, phase, changed_at, why FROM moves ORDER BY id");
    all.fetch_all(&stores.pool).await.unwrap()
}

/// Every spread's project, server and phase, readable or not.
async fn spreads(stores: &PgStores) -> Vec<(String, String, String)> {
    let all = sqlx::query_as("SELECT project, server, phase FROM spreads ORDER BY project, server");
    all.fetch_all(&stores.pool).await.unwrap()
}

async fn unread_on(stores: &PgStores) -> Vec<ServerId> {
    stores.unread_on(&["srv_1", "srv_2", "srv_3"].map(server)).await.unwrap()
}

async fn ends(stores: &PgStores, id: &str) -> u32 {
    stores.end_unread(&server(id), at(50), at(101), WHY).await.unwrap()
}

fn cancelled(id: &str) -> (String, String, i64, Option<String>) {
    (id.to_owned(), "cancelled".to_owned(), 101, Some(WHY.to_owned()))
}

async fn starts(stores: &PgStores, app: &Placement, to: &str) -> bool {
    let to = server(to);
    let failed = FailedApp { app, to: &to, memory_mb: 512, cutoff: at(50), now: at(101), why: WHY };
    stores.fail_over_telling(stores, failed, &word(101, "started again"), None).await.unwrap()
}

/// mov_1 of `project` from `from` to `to`, taken as far as `events` go, with a cause nobody here can read.
async fn left_after(stores: &PgStores, project: &str, (from, to): (&str, &str), events: &[MoveEvent]) {
    assert!(stores.book(booking("mov_1", project, from, to)).await.unwrap());
    let id = MoveId::parse("mov_1").unwrap();
    for event in events {
        assert!(stores.advance(&id, *event, at(6), None).await.unwrap(), "{event:?}");
    }
    unread(stores, "mov_1").await;
}

/// The same, booked or staged.
async fn left_moving(stores: &PgStores, project: &str, ends: (&str, &str), staged: bool) {
    left_after(stores, project, ends, if staged { &[MoveEvent::Stage] } else { &[] }).await;
}

/// What takes a booked move to switched, and to started.
const SWITCHED: [&[MoveEvent]; 2] =
    [&[MoveEvent::Stage, MoveEvent::Switch], &[MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start]];

#[test]
fn an_app_starts_where_a_spread_of_it_that_nobody_can_read_is_and_that_ends() {
    run(async {
        let stores = servers().await;
        // Room for the app alone, which its spread holds.
        calls(&stores, "srv_2", 100, 512).await;
        let shop = placed(&stores, "shop", "srv_1").await;
        spread_in(&stores, "shop", "srv_2", "warming").await;
        let as_it_was = spreads(&stores).await;

        calls(&stores, "srv_1", 60, 4096).await;
        assert!(!starts(&stores, &shop, "srv_2").await, "srv_1's agent called after the cutoff");
        assert_eq!(spreads(&stores).await, as_it_was, "a refused failover ends no spread");
        assert!(said(&stores).await.is_empty());

        sqlx::query("UPDATE servers SET last_seen = 10 WHERE id = 'srv_1'")
            .execute(&stores.pool)
            .await
            .unwrap();
        assert!(starts(&stores, &shop, "srv_2").await);
        assert_eq!(stores.placements().await.unwrap()[0].server, server("srv_2"));
        assert!(spreads(&stores).await.is_empty());
        assert_eq!(said(&stores).await, ["started again"], "nobody has words for the spread");
    });
}

/// A spread whose phase reads and whose memory does not is on no list either.
#[test]
fn an_app_starts_where_a_starting_spread_of_it_that_nobody_can_read_is() {
    run(async {
        let stores = servers().await;
        let shop = placed(&stores, "shop", "srv_1").await;
        spread_in(&stores, "shop", "srv_2", "starting").await;
        assert!(!starts(&stores, &shop, "srv_2").await, "a spread that reads and starts refuses it");
        sqlx::query("UPDATE spreads SET memory_mb = -1").execute(&stores.pool).await.unwrap();
        assert!(starts(&stores, &shop, "srv_2").await);
        assert!(spreads(&stores).await.is_empty());
    });
}

#[test]
fn a_preview_that_starts_elsewhere_ends_no_spread_of_its_projects_production() {
    run(async {
        let stores = servers().await;
        let mut preview = placed(&stores, "shop", "srv_1").await;
        sqlx::query("UPDATE placements SET environment = 'preview'").execute(&stores.pool).await.unwrap();
        preview.environment = EnvTarget::Preview;
        spread_in(&stores, "shop", "srv_2", "warming").await;
        assert!(starts(&stores, &preview, "srv_2").await);
        assert_eq!(spreads(&stores).await.len(), 1);
    });
}

#[test]
fn a_move_onto_a_failed_server_that_nobody_can_read_ends_and_both_its_servers_are_free() {
    run(async {
        for staged in [false, true] {
            let stores = servers().await;
            placed(&stores, "shop", "srv_2").await;
            left_moving(&stores, "shop", ("srv_2", "srv_1"), staged).await;
            let again = booking("mov_2", "shop", "srv_2", "srv_3");
            assert!(!stores.book(again.clone()).await.unwrap(), "staged: {staged}: the move is under way");
            assert_eq!(unread_on(&stores).await, ["srv_1", "srv_2"].map(server));

            assert_eq!(ends(&stores, "srv_1").await, 1);
            assert_eq!(moves(&stores).await, [cancelled("mov_1")]);
            assert_eq!(unread_on(&stores).await, []);
            assert!(said(&stores).await.is_empty(), "nobody has words for it");
            assert!(stores.book(again).await.unwrap(), "srv_2 takes a booking again");
            assert!(
                stores.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap()
            );
            assert!(stores.retire(&server("srv_1")).await.unwrap(), "nothing holds srv_1 in the pool");
        }
    });
}

#[test]
fn a_move_off_a_failed_server_that_nobody_can_read_ends_though_its_app_stays() {
    run(async {
        for staged in [false, true] {
            let stores = servers().await;
            let shop = placed(&stores, "shop", "srv_1").await;
            left_moving(&stores, "shop", ("srv_1", "srv_2"), staged).await;
            assert_eq!(ends(&stores, "srv_1").await, 1);
            assert_eq!(moves(&stores).await, [cancelled("mov_1")]);
            assert_eq!(stores.placements().await.unwrap(), [shop]);
            assert!(said(&stores).await.is_empty());
        }
    });
}

/// Shop, whose move off srv_1 nobody can read and has gone as far as `events`: it holds srv_1, which drains, and shop.
async fn switched_off_srv_1(events: &[MoveEvent]) -> (PgStores, Placement) {
    let stores = servers().await;
    placed(&stores, "shop", "srv_1").await;
    left_after(&stores, "shop", ("srv_1", "srv_2"), events).await;
    assert!(stores.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(!stores.retire(&server("srv_1")).await.unwrap(), "the move holds srv_1");
    let again = booking("mov_2", "shop", "srv_2", "srv_3");
    assert!(!stores.book(again).await.unwrap(), "the move holds its app");
    let home = stores.placements().await.unwrap().remove(0);
    (stores, home)
}

/// `FailoverCancelSwitched` in `specs/tla/Moves.tla`.
async fn ends_and_its_app_stays_on_the_target(events: &[MoveEvent]) {
    let (stores, home) = switched_off_srv_1(events).await;
    assert_eq!(home.server, server("srv_2"));
    assert_eq!(unread_on(&stores).await, [server("srv_1")], "nothing else is on it");
    assert_eq!(ends(&stores, "srv_1").await, 1);
    assert_eq!(moves(&stores).await, [cancelled("mov_1")]);
    assert_eq!(stores.placements().await.unwrap(), [home]);
    assert_eq!(unread_on(&stores).await, []);
    assert!(said(&stores).await.is_empty(), "nobody has words for it");
    assert!(stores.retire(&server("srv_1")).await.unwrap(), "nothing holds srv_1 in the pool");
    let again = booking("mov_2", "shop", "srv_2", "srv_3");
    assert!(stores.book(again).await.unwrap(), "shop and srv_2 take a booking again");
}

#[test]
fn a_switched_move_off_a_failed_server_that_nobody_can_read_ends_and_its_app_stays() {
    run(ends_and_its_app_stays_on_the_target(SWITCHED[0]));
}

#[test]
fn a_started_move_off_a_failed_server_that_nobody_can_read_ends_and_its_app_stays() {
    run(ends_and_its_app_stays_on_the_target(SWITCHED[1]));
}

/// The server it left may forward its app's requests still (`MovesFailMC.must-fail-hasty.cfg`).
#[test]
fn a_move_that_switched_onto_a_failed_server_and_nobody_can_read_ends_with_its_apps_failover_alone() {
    run(async {
        for events in SWITCHED {
            let stores = servers().await;
            placed(&stores, "shop", "srv_2").await;
            left_after(&stores, "shop", ("srv_2", "srv_1"), events).await;
            let as_it_was = moves(&stores).await;
            assert_eq!(stores.unread_on(&[server("srv_1")]).await.unwrap(), [], "{events:?}");
            assert_eq!(unread_on(&stores).await, [server("srv_2")], "{events:?}: it left srv_2");
            assert_eq!(ends(&stores, "srv_1").await, 0, "{events:?}");
            assert_eq!(ends(&stores, "srv_2").await, 0, "{events:?}: srv_2's agent calls");
            assert_eq!(moves(&stores).await, as_it_was);

            let shop = stores.placements().await.unwrap().remove(0);
            assert!(starts(&stores, &shop, "srv_3").await);
            assert_eq!(moves(&stores).await, [cancelled("mov_1")]);
        }
    });
}

#[test]
fn a_move_that_switched_off_a_failed_server_and_reads_is_left() {
    run(async {
        for events in SWITCHED {
            let stores = servers().await;
            placed(&stores, "shop", "srv_1").await;
            moved_by(&stores, "srv_2", events).await;
            let as_it_was = moves(&stores).await;
            assert_eq!(unread_on(&stores).await, []);
            assert_eq!(ends(&stores, "srv_1").await, 0);
            assert_eq!(moves(&stores).await, as_it_was);
        }
    });
}

#[test]
fn a_spread_on_a_failed_server_that_nobody_can_read_ends() {
    run(async {
        let stores = servers().await;
        placed(&stores, "shop", "srv_2").await;
        spread_in(&stores, "shop", "srv_1", "warming").await;
        assert_eq!(unread_on(&stores).await, [server("srv_1")]);
        assert_eq!(ends(&stores, "srv_1").await, 1);
        assert!(spreads(&stores).await.is_empty() && said(&stores).await.is_empty());
        assert!(stores.stand(&server("srv_1"), Standing::Active, Standing::Draining, false).await.unwrap());
        assert!(stores.retire(&server("srv_1")).await.unwrap());
    });
}

#[test]
fn what_reads_and_what_touches_healthy_servers_alone_is_left() {
    run(async {
        let stores = servers().await;
        for (project, on) in [("shop", "srv_1"), ("blog", "srv_3"), ("docs", "srv_3")] {
            placed(&stores, project, on).await;
        }
        spread_in(&stores, "docs", "srv_1", "serving").await;
        spread_in(&stores, "docs", "srv_2", "warming").await;
        assert!(stores.book(booking("mov_1", "shop", "srv_1", "srv_2")).await.unwrap());
        calls(&stores, "srv_4", 100, 4096).await;
        assert!(stores.book(booking("mov_2", "blog", "srv_3", "srv_4")).await.unwrap());
        unread(&stores, "mov_2").await;
        let as_it_was = (moves(&stores).await, spreads(&stores).await);
        assert_eq!(unread_on(&stores).await, ["srv_2", "srv_3"].map(server), "nothing unread is on srv_1");
        for id in ["srv_1", "srv_2", "srv_3", "srv_4", "srv_9"] {
            assert_eq!(ends(&stores, id).await, 0, "{id}");
        }
        assert_eq!((moves(&stores).await, spreads(&stores).await), as_it_was);
        let read: Vec<Spread> = stores.spreads().await.unwrap();
        assert_eq!(read.iter().map(|s| s.phase).collect::<Vec<_>>(), [SpreadPhase::Serving]);
    });
}

/// An agent's call takes no lock of the pool's, only its server's row.
#[test]
fn an_agents_call_lands_wholly_before_or_after_what_nobody_can_read_ends() {
    run(async {
        let stores = servers().await;
        placed(&stores, "shop", "srv_2").await;
        placed(&stores, "blog", "srv_2").await;
        left_moving(&stores, "shop", ("srv_2", "srv_1"), false).await;
        spread_in(&stores, "blog", "srv_1", "warming").await;
        let as_it_was = (moves(&stores).await, spreads(&stores).await);
        let mut call = stores.pool.begin().await.unwrap();
        sqlx::query("UPDATE servers SET last_seen = 90 WHERE id = 'srv_1'")
            .execute(&mut *call)
            .await
            .unwrap();
        let ending = tokio::spawn({
            let stores = stores.clone();
            async move { ends(&stores, "srv_1").await }
        });
        while !ending.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        call.commit().await.unwrap();
        assert_eq!(ending.await.unwrap(), 0, "srv_1's agent called at 90, after the cutoff");
        assert_eq!((moves(&stores).await, spreads(&stores).await), as_it_was);
    });
}
