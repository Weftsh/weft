//! Real concurrency for a failed server's apps (decision 0177, `specs/tla/ServerFailover.tla`): control planes
//! failing over at once never give a server more than it has room for, an agent's call lands wholly before or
//! after a failover off its server, and so does a step of a move the failover ends.

use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, ServerId,
    TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStore};

use super::{PgStores, fresh, run};

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

async fn calls(stores: &PgStores, id: &str, ms: u64, memory_mb: u64) {
    let report = AgentReport::new("0.1.0", Some(memory_mb));
    assert!(stores.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(ms)).await.unwrap());
}

async fn placed(stores: &PgStores, project: &str, on: &str) -> Placement {
    let placement = Placement {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(2),
    };
    stores.place(placement).await.unwrap().unwrap()
}

/// Whether a statement on this database waits for a lock another transaction holds.
pub(super) async fn waiting_on_a_lock(stores: &PgStores) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')",
    )
    .fetch_one(&stores.pool)
    .await
    .unwrap()
}

#[test]
fn control_planes_failing_over_at_once_never_give_a_server_more_than_its_room() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut apps = Vec::new();
        for n in 1..=20 {
            let (failed, project) = (format!("srv_{n}"), format!("app{n}"));
            calls(&stores, &failed, 10, 4096).await;
            apps.push(placed(&stores, &project, &failed).await);
        }
        calls(&stores, "srv_room", 100, 512).await;
        let tasks: Vec<_> = apps
            .iter()
            .chain(&apps)
            .map(|app| {
                let (stores, app) = (stores.clone(), app.clone());
                tokio::spawn(async move {
                    let (cutoff, now) = (Timestamp::from_millis(50), Timestamp::from_millis(101));
                    stores
                        .fail_over(&app, &server("srv_room"), app.memory_mb, cutoff, now, "failed")
                        .await
                        .unwrap()
                })
            })
            .collect();
        let mut landed = 0;
        for task in tasks {
            landed += usize::from(task.await.unwrap());
        }
        let on_it =
            stores.placements().await.unwrap().iter().filter(|p| p.server == server("srv_room")).count();
        assert_eq!((landed, on_it), (1, 1), "srv_room has room for one app of 512 MB");
    });
}

#[test]
fn an_agents_call_lands_wholly_before_or_after_a_failover_off_its_server() {
    run(async {
        let (stores, ()) = fresh().await;
        calls(&stores, "srv_1", 10, 4096).await;
        let shop = placed(&stores, "shop", "srv_1").await;
        calls(&stores, "srv_2", 100, 4096).await;
        let mut call = stores.pool.begin().await.unwrap();
        sqlx::query("UPDATE servers SET last_seen = 90 WHERE id = 'srv_1'")
            .execute(&mut *call)
            .await
            .unwrap();
        let failing = tokio::spawn({
            let (stores, shop) = (stores.clone(), shop.clone());
            async move {
                let (cutoff, now) = (Timestamp::from_millis(50), Timestamp::from_millis(101));
                stores
                    .fail_over(&shop, &server("srv_2"), shop.memory_mb, cutoff, now, "failed")
                    .await
                    .unwrap()
            }
        });
        while !failing.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        call.commit().await.unwrap();
        assert!(
            !failing.await.unwrap(),
            "srv_1's agent called at 90, after the cutoff, as the failover read it"
        );
        let still = stores.placements().await.unwrap();
        assert_eq!(still.first().map(|p| p.server.clone()), Some(server("srv_1")));
    });
}

/// `shop` moved by mov_1 from srv_1 onto srv_3, booked, staged and switched at 6.
async fn switched_onto(stores: &PgStores, to: &str) -> (MoveId, Placement) {
    let id = MoveId::parse("mov_1").unwrap();
    let booking = Move {
        id: id.clone(),
        team: TeamId::first(),
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server(to),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(5),
        changed_at: Timestamp::from_millis(5),
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(stores.book(booking).await.unwrap());
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        assert!(stores.advance(&id, event, Timestamp::from_millis(6), None).await.unwrap(), "{event:?}");
    }
    let shop = stores.placements().await.unwrap().into_iter().find(|p| p.server == server(to)).unwrap();
    (id, shop)
}

#[test]
fn a_step_of_a_move_lands_wholly_before_or_after_the_failover_that_ends_it() {
    run(async {
        let (stores, ()) = fresh().await;
        calls(&stores, "srv_1", 100, 4096).await;
        calls(&stores, "srv_3", 10, 4096).await;
        placed(&stores, "shop", "srv_1").await;
        calls(&stores, "srv_2", 100, 4096).await;
        let (id, shop) = switched_onto(&stores, "srv_3").await;
        // The moves loop starting the move, as `advance` does it: under the pool's lock it reads the move switched,
        // and writes it started.
        let mut step = crate::pool::locked(&stores).await.unwrap();
        let read: String = sqlx::query_scalar("SELECT phase FROM moves WHERE id = $1")
            .bind(id.as_str())
            .fetch_one(&mut *step)
            .await
            .unwrap();
        assert_eq!(read, "switched");
        let failing = tokio::spawn({
            let (stores, shop) = (stores.clone(), shop.clone());
            async move {
                let (cutoff, now) = (Timestamp::from_millis(50), Timestamp::from_millis(101));
                stores
                    .fail_over(&shop, &server("srv_2"), shop.memory_mb, cutoff, now, "srv_3 failed")
                    .await
                    .unwrap()
            }
        });
        while !failing.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        sqlx::query("UPDATE moves SET phase = 'started', changed_at = 102 WHERE id = $1")
            .bind(id.as_str())
            .execute(&mut *step)
            .await
            .unwrap();
        step.commit().await.unwrap();
        assert!(failing.await.unwrap(), "srv_3's agent is quiet and srv_2 has room");
        let ended = stores.find_move(&id).await.unwrap().unwrap();
        assert_eq!(
            (ended.phase, ended.why.as_deref()),
            (MovePhase::Cancelled, Some("srv_3 failed")),
            "the failover ends the move as it finds it, started, never to be started after"
        );
        let now = stores.placements().await.unwrap();
        assert_eq!(now.first().map(|p| p.server.clone()), Some(server("srv_2")));
    });
}
