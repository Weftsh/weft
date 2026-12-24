//! What an answer says of its own time at the database, held to what a relay before a real Postgres saw go by, and to
//! what product analytics is sent (decision 0028).

use axum::Router;
use axum::http::{Method, header};
use serde_json::{Value, json};
use tracing::instrument::WithSubscriber;
use weft_adapter_fakes::RecordingAnalytics;

use super::super::session_tests::{Sent, send};
use super::super::tests::TOKEN;
use super::relay::{Counted, Relay, Trip, new_database};
use super::teams::plane;
use crate::http::router;

/// `total`, `db` and the number of statements an answer says it took.
fn told(sent: &Sent) -> (f64, f64, usize) {
    let said = sent.headers.get("server-timing").unwrap().to_str().unwrap();
    let said = said.strip_prefix("total;dur=").unwrap().strip_suffix(" statements\"").unwrap();
    let (total, rest) = said.split_once(", db;dur=").unwrap();
    let (database, statements) = rest.split_once(";desc=\"").unwrap();
    (total.parse().unwrap(), database.parse().unwrap(), statements.parse().unwrap())
}

/// Every statement the relay saw run: sqlx tells of no `BEGIN`.
fn ran(made: &Counted) -> usize {
    made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words != "BEGIN")).count()
}

/// Asked as the control plane answers, through its own subscriber.
async fn ask(app: &Router, method: Method, path: &str, key: &str, body: Option<Value>) -> Sent {
    let bearer = format!("Bearer {TOKEN}");
    let key = (header::HeaderName::from_static("idempotency-key"), key);
    let headers = [(header::AUTHORIZATION, bearer.as_str()), key];
    let (subscriber, _telemetry, _logs) = crate::telemetry::subscriber();
    let sent = send(app, method, path, &headers, body).with_subscriber(subscriber).await;
    assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
    sent
}

#[tokio::test]
async fn an_answer_and_its_event_say_the_statements_postgres_saw_and_none_of_their_words() {
    // The pool opens connections beside the calls.
    weft_testkit::heard_on_every_thread();
    let relay = Relay::to(&new_database("timing").await).await;
    let analytics = RecordingAnalytics::default();
    let app = router(plane(&relay.url).await.with_analytics(analytics.clone()));
    let shop = || Some(json!({"name": "shop", "repo": "acme/shop"}));

    let mut said = Vec::new();
    for (method, path, body) in [
        (Method::POST, "/v1/projects", shop()),
        (Method::GET, "/v1/projects", None),
        (Method::GET, "/v1/projects/shop", None),
    ] {
        relay.take();
        let sent = ask(&app, method, path, "first", body).await;
        let (total, database, statements) = told(&sent);
        let made = relay.take();
        assert_eq!(statements, ran(&made), "{path}: {made:?}");
        assert!(statements > 0 && database > 0.0 && total >= database, "{path}: {total} {database}");
        said.push((total, database, statements));
    }

    // The same write again is answered from what was kept: with what this call took, and with no event of its own.
    relay.take();
    let again = ask(&app, Method::POST, "/v1/projects", "first", shop()).await;
    let made = relay.take();
    assert!(again.headers.contains_key("idempotent-replayed"));
    assert_eq!(told(&again).2, ran(&made), "{made:?}");
    assert!(told(&again).2 < said[0].2, "{said:?}");

    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = analytics.captured();
    let named: Vec<&str> = events.iter().map(|event| event.event.as_str()).collect();
    assert_eq!(named, ["projects.create", "projects.list", "projects.get"]);
    for (event, (total, database, statements)) in events.iter().zip(said) {
        assert_eq!(event.numbers["database_statements"], u64::try_from(statements).unwrap(), "{event:?}");
        for (number, told) in [("took_ms", total), ("database_ms", database)] {
            let sent = f64::from(u32::try_from(event.numbers[number]).unwrap());
            assert!((sent - told).abs() <= 0.6, "{number} is not the header's {told}: {event:?}");
        }
        let words = format!("{event:?}");
        assert!(!["SELECT", "INSERT", "UPDATE"].iter().any(|word| words.contains(word)), "{words}");
    }
}
