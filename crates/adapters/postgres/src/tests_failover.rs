//! Real concurrency for a failed server's apps (decision 0177, `specs/tla/ServerFailover.tla`): control planes
//! failing over at once never give a server more than it has room for, and an agent's call lands wholly before or
//! after a failover off its server.

use weft_domain::{AgentReport, EnvTarget, Placement, ProjectId, ServerId, TeamId, Timestamp};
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
async fn waiting_on_a_lock(stores: &PgStores) -> bool {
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
                    stores.fail_over(&app, &server("srv_room"), cutoff, now).await.unwrap()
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
                stores.fail_over(&shop, &server("srv_2"), cutoff, now).await.unwrap()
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
