use weft_domain::{AgentReport, MoveEvent, MoveId, MovePhase, Placement};
use weft_ports::{MoveStore as _, ServerStore as _};

use super::*;
use crate::tests::{fresh, run};

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// `project`'s production moves for memory from `from` to `to`, booked at `ms`.
async fn moves(stores: &PgStores, name: &str, project: &str, (from, to): (&str, &str), ms: u64) {
    let (project, environment) = (ProjectId::parse(project).unwrap(), EnvTarget::Production);
    let at = Timestamp::from_millis(ms);
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
    for id in [from, to] {
        assert!(stores.seen(&server(id), &TeamId::first(), &report, at).await.unwrap());
    }
    let (server, to) = (server(from), server(to));
    let app = Placement { project, environment, server, memory_mb: 512, placed_at: at };
    stores.place(app.clone()).await.unwrap().unwrap();
    let booking = Move {
        id: MoveId::parse(name).unwrap(),
        team: TeamId::first(),
        project: app.project,
        environment,
        from: app.server,
        to,
        memory_mb: 2048,
        phase: MovePhase::Booked,
        cause: MoveCause::Memory,
        booked_at: at,
        changed_at: at,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(stores.book(booking).await.unwrap(), "{name}");
}

fn ids(moves: &[Move]) -> Vec<&str> {
    moves.iter().map(|m| m.id.as_str()).collect()
}

/// As a later release may write one, before an operator goes back to this one.
#[test]
fn a_move_whose_cause_nobody_can_read_costs_itself_alone() {
    run(async {
        let (stores, ()) = fresh().await;
        moves(&stores, "mov_1", "shop", ("srv_1", "srv_2"), 5).await;
        moves(&stores, "mov_2", "blog", ("srv_3", "srv_4"), 6).await;
        for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
            let at = Timestamp::from_millis(7);
            assert!(stores.advance(&MoveId::parse("mov_1").unwrap(), event, at, None).await.unwrap());
        }
        moves(&stores, "mov_3", "docs", ("srv_1", "srv_2"), 8).await;
        assert_eq!(ids(&stores.moving().await.unwrap()), ["mov_1", "mov_2", "mov_3"]);

        let later = "UPDATE moves SET cause = 'tidying' WHERE id = 'mov_1'";
        assert_eq!(sqlx::query(later).execute(&stores.pool).await.unwrap().rows_affected(), 1);
        assert_eq!(ids(&stores.moving().await.unwrap()), ["mov_2", "mov_3"]);
        assert_eq!(ids(&stores.moving_in(&TeamId::first()).await.unwrap()), ["mov_2", "mov_3"]);
        assert_eq!(ids(&stores.moves_off(&server("srv_1")).await.unwrap()), ["mov_3"]);
    });
}

#[test]
fn finds_the_cancelled_moves_of_an_app_through_the_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {CANCELLED}"));
        let explained = sqlx::query_scalar(explained).bind("shop").bind("production").bind("memory");
        let plan: Vec<String> = explained.bind(5_i64).fetch_all(&mut *asked).await.unwrap();
        assert!(plan.iter().any(|line| line.contains("moves_of_app")), "{plan:?}");
    });
}
