//! Real concurrency for what a server's team is told (decisions 0074 and 0177, `specs/tla/ServerOffline.tla`): control
//! planes looking and failing it over at once tell the team once that the server went offline, and once that it is
//! back. And of its first calls, which come at once too, one alone is the first.

use std::sync::atomic::{AtomicUsize, Ordering};

use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
use weft_ports::{Heartbeat, ServerStore, TellsOfServers};
use weft_testkit::tells_of_servers::{said, word};

use super::failover::waiting_on_a_lock;
use super::{fresh, run};

/// The team `weft_testkit::tells_of_servers::word` speaks to.
fn ours() -> TeamId {
    word(0, "").entry.team
}

/// `n` control planes asking at once, through `ask`: how many the store answered with a change.
async fn at_once<F, Fut>(n: usize, ask: F) -> usize
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool> + Send + 'static,
{
    let tasks: Vec<_> = (0..n).map(|_| tokio::spawn(ask())).collect();
    let mut changed = 0;
    for task in tasks {
        changed += usize::from(task.await.unwrap());
    }
    changed
}

#[test]
fn twenty_control_planes_looking_at_once_tell_the_team_once_each_way() {
    run(async {
        let (stores, ()) = fresh().await;
        let srv = ServerId::parse("srv_1").unwrap();
        let report = AgentReport::new("0.1.0", Some(2048));
        let at = Timestamp::from_millis;
        assert!(stores.seen(&srv, &ours(), &report, at(10_000)).await.unwrap());
        let offline =
            at_once(20, || {
                let (stores, srv) = (stores.clone(), srv.clone());
                async move {
                    stores.went_offline(&stores, &srv, at(10_000), &word(70_000, "offline")).await.unwrap()
                }
            })
            .await;
        assert_eq!(offline, 1, "told it went offline {offline} times");
        assert!(stores.seen(&srv, &ours(), &report, at(90_000)).await.unwrap());
        let back = at_once(20, || {
            let (stores, srv) = (stores.clone(), srv.clone());
            async move {
                let back = word(90_000, "back");
                stores.came_back(&stores, &srv, at(10_000), at(60_000), &back).await.unwrap()
            }
        })
        .await;
        assert_eq!(back, 1, "told it is back {back} times");
        assert_eq!(said(&stores).await, ["offline", "back"], "and the log says each once");
    });
}

/// Ten control planes looking and ten whose failover moved one of the server's apps, all at once: the team is told
/// once that it went offline, whichever asks first.
#[test]
fn control_planes_looking_and_failing_over_at_once_tell_the_team_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let srv = ServerId::parse("srv_1").unwrap();
        let report = AgentReport::new("0.1.0", Some(2048));
        let at = Timestamp::from_millis;
        assert!(stores.seen(&srv, &ours(), &report, at(10_000)).await.unwrap());
        let asked = AtomicUsize::new(0);
        let offline = at_once(20, || {
            let (stores, srv) = (stores.clone(), srv.clone());
            let looks = asked.fetch_add(1, Ordering::Relaxed).is_multiple_of(2);
            async move {
                let (last, offline) = (at(10_000), word(70_000, "offline"));
                match looks {
                    true => stores.went_offline(&stores, &srv, last, &offline).await.unwrap(),
                    false => stores.failed(&stores, &srv, last, &offline).await.unwrap(),
                }
            }
        })
        .await;
        assert_eq!(offline, 1, "told it went offline {offline} times");
    });
}

/// `specs/tla/FirstCall.tla`: this call began while the first one's write was not there to be seen, and waits for it.
#[test]
fn a_call_that_waited_for_the_first_ones_write_is_not_the_first_too() {
    run(async {
        let (stores, ()) = fresh().await;
        for (of, answer) in [("team_a", Heartbeat::Again), ("team_b", Heartbeat::AnotherTeams)] {
            let server = ServerId::parse(&format!("srv_of_{of}")).unwrap();
            let mut first = stores.pool.begin().await.unwrap();
            sqlx::query(
                "INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ($1, $2, '0.1.0', 5, 5)",
            )
            .bind(server.as_str())
            .bind(of)
            .execute(&mut *first)
            .await
            .unwrap();
            let second = tokio::spawn({
                let stores = stores.clone();
                async move {
                    let (team, report) = (TeamId::parse("team_a").unwrap(), AgentReport::new("0.1.0", None));
                    stores.called(&server, &team, &report, Timestamp::from_millis(5)).await
                }
            });
            while !second.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::task::yield_now().await;
            }
            first.commit().await.unwrap();
            assert_eq!(second.await.unwrap().unwrap(), answer);
        }
    });
}
