//! Webhooks and their outbox on Postgres, as many control planes at once leave them, and as one of another release does.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::{
    MOST_WEBHOOKS, TeamId, Timestamp, WEBHOOK_GIVE_UP_AFTER, WEBHOOK_LEASE, WebhookDeliveryStatus,
    WebhookEndpoint, WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{WebhookMessage, WebhookQueued, WebhookStore};

use super::{fresh, run};
use crate::PgStores;

const NOW: Timestamp = Timestamp::from_millis(1_000_000_000);

fn endpoint(team: &str, id: &str) -> WebhookEndpoint {
    WebhookEndpoint {
        id: WebhookEndpointId::parse(id).unwrap(),
        team: TeamId::parse(team).unwrap(),
        url: WebhookUrl::parse("https://hooks.example.com/weft").unwrap(),
        events: vec![WebhookEventType::DeploySucceeded],
        enabled: true,
        sealed_secret: b"sealed".to_vec(),
        created_at: NOW,
        updated_at: NOW,
        left_out_at: None,
    }
}

async fn queue(stores: &PgStores, hook: &WebhookEndpoint, msg_id: &str) -> WebhookQueued {
    let event = WebhookEventType::DeploySucceeded;
    let message = WebhookMessage { event, msg_id, payload: "{}", due: NOW };
    stores.enqueue(&hook.team, &hook.id, &message, 100).await.unwrap()
}

/// The count was read before the insert: creates at once passed it, and one event then went to as many as were made.
#[test]
fn creates_at_once_never_pass_the_limit() {
    run(async {
        let (stores, ()) = fresh().await;
        let tasks: Vec<_> = (0..MOST_WEBHOOKS + 10)
            .map(|n| {
                let stores = stores.clone();
                tokio::spawn(async move { stores.create(&endpoint("team_a", &format!("whook_{n}"))).await })
            })
            .collect();
        let mut made = 0;
        for task in tasks {
            made += usize::from(task.await.unwrap().unwrap());
        }
        assert_eq!(made, MOST_WEBHOOKS);
        assert_eq!(stores.list(&TeamId::parse("team_a").unwrap()).await.unwrap().len(), MOST_WEBHOOKS);
    });
}

#[test]
fn an_event_told_by_many_at_once_is_queued_once_and_each_delivery_claimed_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let hook = endpoint("team_a", "whook_a");
        stores.create(&hook).await.unwrap();
        let tasks: Vec<_> = (0..16)
            .map(|n| {
                let (stores, hook) = (stores.clone(), hook.clone());
                // Four events, each told by four control planes.
                tokio::spawn(async move { queue(&stores, &hook, &format!("msg_{}", n % 4)).await })
            })
            .collect();
        let mut queued = 0;
        for task in tasks {
            queued += usize::from(matches!(task.await.unwrap(), WebhookQueued::Queued(_)));
        }
        assert_eq!(queued, 4);
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let stores = stores.clone();
                tokio::spawn(async move { stores.claim(NOW, WEBHOOK_LEASE, 3).await })
            })
            .collect();
        let mut claimed = Vec::new();
        for task in tasks {
            claimed.extend(task.await.unwrap().unwrap().into_iter().map(|row| (row.id, row.tries)));
        }
        let once: BTreeSet<_> = claimed.iter().copied().collect();
        assert_eq!(once.len(), claimed.len(), "none handed out twice: {claimed:?}");
        assert!(claimed.iter().all(|(_, tries)| *tries == 1), "{claimed:?}");
    });
}

/// Control planes whose looks read at once each find the event missing: one of them queues it
/// (`OutageEventsMC.must-fail-trusting.cfg`).
#[test]
fn looks_that_all_found_an_event_missing_queue_it_once() {
    run(async {
        const LOOKS: usize = 8;
        let (stores, ()) = fresh().await;
        let hook = endpoint("team_a", "whook_a");
        stores.create(&hook).await.unwrap();
        let all_read = std::sync::Arc::new(tokio::sync::Barrier::new(LOOKS));
        let tasks: Vec<_> = (0..LOOKS)
            .map(|_| {
                let (stores, hook, all_read) = (stores.clone(), hook.clone(), all_read.clone());
                tokio::spawn(async move {
                    let told = [(&hook.team, "msg_1")];
                    let read = stores.missing(WebhookEventType::DeploySucceeded, &told).await.unwrap();
                    all_read.wait().await;
                    (read, queue(&stores, &hook, "msg_1").await)
                })
            })
            .collect();
        let mut queued = 0;
        for task in tasks {
            let (read, answer) = task.await.unwrap();
            assert_eq!(read, [(0, hook.clone())]);
            queued += usize::from(matches!(answer, WebhookQueued::Queued(_)));
        }
        assert_eq!(queued, 1);
    });
}

/// A release that knows one more event wrote its rows, and is rolled back to one that does not: one such row failed every
/// claim after it had leased the rows beside it, and no team's delivery was sent again.
#[test]
fn rows_a_later_release_wrote_hold_up_no_other_and_are_given_up_after_a_day() {
    run(async {
        let (stores, ()) = fresh().await;
        let hook = endpoint("team_a", "whook_a");
        stores.create(&hook).await.unwrap();
        queue(&stores, &hook, "msg_later").await;
        queue(&stores, &hook, "msg_known").await;
        for later in [
            "UPDATE webhook_deliveries SET event = 'deploy.promoted' WHERE msg_id = 'msg_later'",
            "UPDATE webhook_endpoints SET events = '{deploy.promoted,deploy.succeeded}'",
        ] {
            sqlx::query(later).execute(&stores.pool).await.unwrap();
        }
        let names = |rows: Vec<weft_domain::WebhookDelivery>| -> Vec<String> {
            rows.into_iter().map(|row| row.msg_id).collect()
        };
        assert_eq!(names(stores.claim(NOW, WEBHOOK_LEASE, 20).await.unwrap()), ["msg_known"]);
        assert_eq!(names(stores.deliveries(&hook.team, &hook.id, 20).await.unwrap()), ["msg_known"]);
        let read = stores.get(&hook.team, &hook.id).await.unwrap().unwrap();
        assert_eq!(read.events, hook.events, "it still listens for what this release sends");
        let off = weft_domain::WebhookChange { enabled: Some(true), ..Default::default() };
        stores.change(&hook.team, &hook.id, &off, NOW).await.unwrap().unwrap();

        let later = |after: Duration| {
            let stores = stores.clone();
            async move {
                stores.claim(NOW.plus(after), WEBHOOK_LEASE, 20).await.unwrap();
                let row: (String, i32) = sqlx::query_as(
                    "SELECT d.status, cardinality(e.events) FROM webhook_deliveries d \
                     JOIN webhook_endpoints e ON e.id = d.endpoint_id WHERE d.msg_id = 'msg_later'",
                )
                .fetch_one(&stores.pool)
                .await
                .unwrap();
                row
            }
        };
        let leased = WebhookDeliveryStatus::Delivering.as_str().to_owned();
        assert_eq!(
            later(WEBHOOK_LEASE).await,
            (leased, 2),
            "left to the release that wrote it, its events kept"
        );
        let up = WEBHOOK_GIVE_UP_AFTER + Duration::from_secs(1);
        assert_eq!(later(up).await.0, WebhookDeliveryStatus::GaveUp.as_str());
    });
}
