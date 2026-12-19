//! Error tracking: the labels on every event's side, `$exception` for panics, 5xx answers and the dashboard's
//! browser errors posted to `/v1/client-errors`.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;
use weft_domain::Captured;

use super::*;
use crate::http::router;
use crate::http::tests::state;

async fn captured(analytics: &RecordingAnalytics) -> Vec<Captured> {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    analytics.captured()
}

fn exceptions(events: &[Captured]) -> Vec<&Captured> {
    events.iter().filter(|e| e.event == "$exception").collect()
}

fn list(event: &Captured) -> Value {
    serde_json::from_str(&event.properties["$exception_list"]).unwrap()
}

/// A PostHog on this machine that answers 200 and hands over every body it was sent.
fn posthog_here() -> (String, std::sync::mpsc::Receiver<(String, Value)>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = line.split_whitespace().nth(1).unwrap().to_owned();
            sent.send((path, serde_json::from_slice(&body).unwrap())).unwrap();
            let _ =
                (&stream).write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    (host, received)
}

fn posted(body: &str, site: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(CLIENT_ERRORS)
        .header("content-type", "application/json")
        .header("host", "cp.weft.test");
    if let Some(site) = site {
        request = request.header("sec-fetch-site", site);
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

async fn status(app: &Router, request: Request<Body>) -> StatusCode {
    app.clone().oneshot(request).await.unwrap().status()
}

#[test]
fn a_panic_is_an_exception_labeled_weft_backend_with_its_message_and_place() {
    let event = panic_captured(
        "thread boom",
        "bins/control-plane/src/errors_tests.rs:1",
        "worker",
        Timestamp::from_millis(0),
    );
    assert_eq!(event.event, "$exception");
    assert_eq!(event.properties["source"], "weft-backend");
    assert_eq!(event.properties["location"], "bins/control-plane/src/errors_tests.rs:1");
    assert_eq!(event.properties["thread"], "worker");
    assert_eq!(list(&event)[0]["type"], "panic");
    assert_eq!(list(&event)[0]["value"], "thread boom");
    assert_eq!(list(&event)[0]["mechanism"]["handled"], false);

    // Sent on this thread, labeled by the adapter, to a PostHog that answers.
    let (host, received) = posthog_here();
    assert!(PostHog::new(&host, "phc_test").send_blocking(&[event], std::time::Duration::from_secs(5)));
    let (_, body) = received.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(body["batch"][0]["properties"]["source"], "weft-backend");
    assert_eq!(body["batch"][0]["properties"]["app"], "weft");
    assert_eq!(body["batch"][0]["properties"]["product"], "weft");
}

#[tokio::test]
async fn a_5xx_answer_is_an_exception_labeled_weft_backend_naming_the_route_not_the_path() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    let app = Router::new()
        .route("/v1/projects/{name}", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/fine", get(|| async { StatusCode::OK }))
        .layer(axum::middleware::from_fn_with_state(state.clone(), report_server_errors::<crate::InMemory>))
        .with_state(state);
    assert_eq!(
        status(&app, Request::builder().uri("/fine").body(Body::empty()).unwrap()).await,
        StatusCode::OK
    );
    let asked = Request::builder().uri("/v1/projects/secret-name?token=abc").body(Body::empty()).unwrap();
    assert_eq!(status(&app, asked).await, StatusCode::INTERNAL_SERVER_ERROR);
    let events = captured(&analytics).await;
    let errors = exceptions(&events);
    assert_eq!(errors.len(), 1, "{events:?}");
    let event = errors[0];
    assert_eq!(event.properties["source"], "weft-backend");
    assert_eq!(event.properties["route"], "/v1/projects/{name}");
    assert_eq!(event.properties["status"], "500");
    assert_eq!(event.properties["method"], "GET");
    let all = format!("{event:?}");
    assert!(!all.contains("secret-name") && !all.contains("abc"), "{all}");
    assert_eq!(list(event)[0]["type"], "HTTP 500");
}

#[tokio::test]
async fn a_dashboard_error_is_forwarded_as_an_exception_labeled_weft_frontend_and_dashboard() {
    let analytics = RecordingAnalytics::default();
    let app = router(state().with_analytics(analytics.clone()));
    let body = json!({
        "type": "TypeError",
        "message": "x is undefined",
        "stack": "TypeError: x is undefined\\n    at f",
        "path": "/project/?token=secret",
    });
    assert_eq!(status(&app, posted(&body.to_string(), Some("same-origin"))).await, StatusCode::NO_CONTENT);
    let events = captured(&analytics).await;
    let errors = exceptions(&events);
    assert_eq!(errors.len(), 1, "{events:?}");
    let event = errors[0];
    assert_eq!(event.properties["source"], "weft-frontend");
    assert_eq!(event.properties["surface"], "dashboard");
    assert_eq!(event.properties["path"], "/project/");
    assert_eq!(list(event)[0]["type"], "TypeError");
    assert_eq!(list(event)[0]["value"], "x is undefined");
}

#[tokio::test]
async fn client_errors_refuses_another_site_a_missing_origin_a_bad_body_and_too_large_a_report() {
    let analytics = RecordingAnalytics::default();
    let app = router(state().with_analytics(analytics.clone()));
    let good = json!({ "type": "Error", "message": "m" }).to_string();
    assert_eq!(status(&app, posted(&good, Some("cross-site"))).await, StatusCode::FORBIDDEN);
    assert_eq!(status(&app, posted(&good, None)).await, StatusCode::FORBIDDEN);
    assert_eq!(status(&app, posted("not json", Some("same-origin"))).await, StatusCode::BAD_REQUEST);
    assert_eq!(status(&app, posted("{}", Some("same-origin"))).await, StatusCode::BAD_REQUEST);
    let large = json!({ "message": "m".repeat(20_000) }).to_string();
    assert_eq!(status(&app, posted(&large, Some("same-origin"))).await, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(exceptions(&captured(&analytics).await).is_empty());
}

#[tokio::test]
async fn client_errors_takes_an_origin_header_naming_this_control_plane() {
    let app = router(state());
    let request = Request::builder()
        .method(Method::POST)
        .uri(CLIENT_ERRORS)
        .header("origin", "http://cp.weft.test")
        .body(Body::from(json!({ "message": "m" }).to_string()))
        .unwrap();
    assert_eq!(status(&app, request).await, StatusCode::NO_CONTENT);
}

#[test]
fn a_minute_lets_through_its_count_and_no_more() {
    let seen = PerMinute::default();
    let now = Timestamp::from_millis(120_000);
    assert!((0..3).all(|_| seen.allow(3, now)));
    assert!(!seen.allow(3, now));
    assert!(seen.allow(3, Timestamp::from_millis(180_000)));
}
