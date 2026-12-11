//! Real concurrency for productions' spreads (decision 0178, `specs/tla/Spreads.tla`): control planes spreading apps
//! at once never give a server more than it has room for, and an agent's call lands wholly before or after its
//! spreads are dropped.

use weft_domain::{
    AgentReport, EnvTarget, Placement, ProjectId, ServerId, Spread, SpreadPhase, TeamId, Timestamp,
};
use weft_ports::{ServerStore, SpreadStore};

use super::failover::waiting_on_a_lock;
use super::{PgStores, fresh, run};

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

async fn calls(stores: &PgStores, id: &str, ms: u64, memory_mb: u64) {
    let report = AgentReport::new("0.1.0", Some(memory_mb));
    assert!(stores.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(ms)).await.unwrap());
}

async fn placed(stores: &PgStores, project: &str, on: &str) {
    let placement = Placement {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(2),
    };
    stores.place(placement).await.unwrap().unwrap();
}

fn spread_of(project: &str, to: &str) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse(project).unwrap(),
        server: server(to),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: Timestamp::from_millis(5),
        left_at: None,
    }
}

#[test]
fn control_planes_spreading_at_once_never_give_a_server_more_than_its_room() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut projects = Vec::new();
        for n in 1..=20 {
            let (home, project) = (format!("srv_{n}"), format!("app{n}"));
            calls(&stores, &home, 100, 4096).await;
            placed(&stores, &project, &home).await;
            projects.push(project);
        }
        calls(&stores, "srv_room", 100, 512).await;
        let tasks: Vec<_> = projects
            .iter()
            .chain(&projects)
            .map(|project| {
                let (stores, spread) = (stores.clone(), spread_of(project, "srv_room"));
                tokio::spawn(async move { stores.spread(spread, Timestamp::from_millis(50)).await.unwrap() })
            })
            .collect();
        let mut landed = 0;
        for task in tasks {
            landed += usize::from(task.await.unwrap());
        }
        let on_it = stores.spreads().await.unwrap().len();
        assert_eq!((landed, on_it), (1, 1), "srv_room has room for one app of 512 MB");
    });
}

#[test]
fn an_agents_call_lands_wholly_before_or_after_its_spreads_are_dropped() {
    run(async {
        let (stores, ()) = fresh().await;
        calls(&stores, "srv_1", 100, 4096).await;
        placed(&stores, "shop", "srv_1").await;
        calls(&stores, "srv_2", 100, 4096).await;
        assert!(stores.spread(spread_of("shop", "srv_2"), Timestamp::from_millis(50)).await.unwrap());
        let mut call = stores.pool.begin().await.unwrap();
        // An agent's call, half-way: it holds srv_2's row, saying the agent called at 200, after the cutoff.
        sqlx::query("UPDATE servers SET last_seen = 200 WHERE id = 'srv_2'")
            .execute(&mut *call)
            .await
            .unwrap();
        let dropping = tokio::spawn({
            let stores = stores.clone();
            async move { stores.drop_on(&server("srv_2"), Timestamp::from_millis(150)).await.unwrap() }
        });
        while !dropping.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        call.commit().await.unwrap();
        assert_eq!(dropping.await.unwrap(), 0, "the call landed first: srv_2 is calling, its spread stays");
        assert_eq!(stores.spreads().await.unwrap().len(), 1);
    });
}
