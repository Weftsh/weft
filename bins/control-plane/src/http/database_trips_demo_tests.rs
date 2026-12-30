//! The demo beside a real Postgres (decision 2431): it makes no trip to it, and answers the same once it is gone.

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::Value;
use weft_contracts::OPERATIONS;

use super::super::session_tests::send;
use super::super::tests::method;
use super::relay::{Relay, new_database, run};
use super::teams::{HERE, plane};
use crate::http::router;

/// Each operation's answer to the browser that carries `cookie`, asked with an idempotency key, as a write is kept under.
async fn answers(app: &Router, cookie: &str) -> Vec<(StatusCode, Value)> {
    let mut all = Vec::new();
    for op in OPERATIONS {
        let headers = [
            (header::COOKIE, cookie),
            (header::ORIGIN, HERE),
            (header::HeaderName::from_static("idempotency-key"), op.id),
        ];
        let sent = send(app, method(op), &op.path.replace(['{', '}'], ""), &headers, None).await;
        all.push((sent.status, serde_json::from_slice(&sent.body).unwrap_or_default()));
    }
    all
}

#[tokio::test]
async fn the_demo_asks_no_store_anything_and_answers_the_same_when_every_store_fails() {
    let url = new_database("demo").await;
    let relay = Relay::to(&url).await;
    let mut plane = plane(&relay.url).await;
    plane.demo.on = true;
    let app = router(plane);
    relay.take();
    let before = answers(&app, "weft_session=demo_look-around").await;
    assert_eq!(relay.take().trips, Vec::new(), "the demo went to the database");

    let (server, name) = url.rsplit_once('/').unwrap();
    run(&format!("{server}/postgres"), &format!("DROP DATABASE {name} WITH (FORCE)")).await;
    // The control: anybody else's session is asked of the store, which cannot say.
    let who = [(header::COOKIE, "weft_session=wbt_somebody")];
    let theirs = send(&app, Method::GET, "/v1/me", &who, None).await;
    assert_eq!(theirs.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answers(&app, "weft_session=demo_look-around").await, before);
}
