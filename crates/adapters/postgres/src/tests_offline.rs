//! Real concurrency for what a server's team is told (decisions 0074 and 0177, `specs/tla/ServerOffline.tla`): control
//! planes looking and failing it over at once tell the team once that the server went offline, and once that it is
//! back.

use std::sync::atomic::{AtomicUsize, Ordering};

use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
use weft_ports::{ServerStore, TellsOfServers};
use weft_testkit::tells_of_servers::{said, word};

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
