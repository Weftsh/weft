//! Who is told how long an answer took (decision 0028): whoever the control plane knows, whatever the answer, and nobody
//! else.

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use weft_adapter_fakes::RecordingAnalytics;
use weft_contracts::OPERATIONS;

use super::router;
use super::session_tests::{Sent, send};
use super::tests::{AGENT_TOKEN, TOKEN, method, path, state};

fn times(sent: &Sent) -> Vec<&str> {
    sent.headers.get_all("server-timing").iter().map(|value| value.to_str().unwrap()).collect()
}

async fn ask(app: &Router, method: Method, path: &str, token: &str) -> Sent {
    let bearer = format!("Bearer {token}");
    send(app, method, path, &[(header::AUTHORIZATION, bearer.as_str())], Some(json!({}))).await
}

#[tokio::test]
async fn every_operation_tells_a_caller_it_knows_and_tells_a_stranger_nothing() {
    let app = router(state());
    for op in OPERATIONS {
        let known = ask(&app, method(op), &path(op), TOKEN).await;
        let told = times(&known);
        assert_eq!(told.len(), 1, "{} answered {}: {told:?}", op.id, known.status);
        let (total, database) = told[0].split_once(", ").unwrap();
        let total: f64 = total.strip_prefix("total;dur=").unwrap().parse().unwrap();
        assert!(total >= 0.0, "{}: {told:?}", op.id);
        assert_eq!(database, "db;dur=0.0;desc=\"0 statements\"", "{}: these stores are in memory", op.id);

        let stranger = ask(&app, method(op), &path(op), "not-a-token").await;
        assert_eq!((stranger.status, times(&stranger)), (StatusCode::UNAUTHORIZED, vec![]), "{}", op.id);
    }
}

#[tokio::test]
async fn nothing_but_an_operation_tells_how_long_it_took() {
    let app = router(state());
    let open = [
        (Method::GET, "/healthz"),
        (Method::GET, "/v1/auth/github"),
        (Method::GET, "/report"),
        (Method::POST, "/report"),
        (Method::POST, "/v1/webhooks/github"),
        (Method::POST, "/v1/webhooks/stripe"),
        (Method::POST, "/v1/agent/claim"),
        (Method::GET, "/v1/not-made-yet"),
    ];
    for (method, path) in open {
        for token in [TOKEN, AGENT_TOKEN, "not-a-token"] {
            let sent = ask(&app, method.clone(), path, token).await;
            assert_eq!(times(&sent), Vec::<&str>::new(), "{method} {path} answered {}", sent.status);
        }
    }
}

#[tokio::test]
async fn an_operations_event_carries_its_times_as_numbers_and_no_other_property_of_its_own() {
    let analytics = RecordingAnalytics::default();
    let app = router(state().with_analytics(analytics.clone()));
    assert_eq!(ask(&app, Method::GET, "/v1/projects", TOKEN).await.status, StatusCode::OK);
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = analytics.captured();
    let [event] = events.as_slice() else { panic!("one event: {events:?}") };
    let named: Vec<&str> = event.properties.keys().map(String::as_str).collect();
    let numbers: Vec<&str> = event.numbers.keys().map(String::as_str).collect();
    assert_eq!(
        (event.event.as_str(), named),
        ("projects.list", vec!["app", "by", "environment", "product", "release"])
    );
    assert_eq!(numbers, ["database_ms", "database_statements", "took_ms"]);
}
