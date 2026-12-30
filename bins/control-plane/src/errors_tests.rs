//! Error tracking: the labels on every event's side, `$exception` for panics, 5xx answers and the dashboard's
//! browser errors posted to `/v1/client-errors`.

use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;
use weft_adapter_posthog::{LANG_JAVASCRIPT, LANG_RUST};
use weft_domain::Captured;
use weft_reach::Trust;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::http::router;
use crate::http::tests::state;

pub(super) async fn captured(analytics: &RecordingAnalytics) -> Vec<Captured> {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    analytics.captured()
}

pub(super) fn exceptions(events: &[Captured]) -> Vec<&Captured> {
    events.iter().filter(|e| e.event == "$exception").collect()
}

fn list(event: &Captured) -> Value {
    serde_json::from_str(event.properties["$exception_list"].as_str()).unwrap()
}

/// PostHog Cymbal rejects `$exception` events whose `platform: "custom"` frames omit `lang`.
fn assert_cymbal_custom_frames(event: &Captured, lang: &str) {
    let frames = &list(event)[0]["stacktrace"]["frames"];
    let frames = frames.as_array().expect("frames");
    assert!(!frames.is_empty(), "expected at least one frame: {event:?}");
    for frame in frames {
        assert_eq!(frame["platform"], "custom", "{frame}");
        let got = frame["lang"].as_str().unwrap_or_default();
        assert!(!got.is_empty(), "lang must be non-empty: {frame}");
        assert_eq!(got, lang, "{frame}");
        assert!(frame["function"].as_str().is_some_and(|f| !f.is_empty()), "{frame}");
    }
}

/// A PostHog on this machine that answers 200 and hands over every body it was sent.
pub(crate) fn posthog_here() -> (String, std::sync::mpsc::Receiver<(String, Value)>) {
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

pub(super) fn posted(body: &str, site: Option<&str>) -> Request<Body> {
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

pub(super) async fn status(app: &Router, request: Request<Body>) -> StatusCode {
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
    assert_cymbal_custom_frames(&event, LANG_RUST);

    // Sent on this thread, labeled by the adapter, to a PostHog that answers.
    let (host, received) = posthog_here();
    assert!(
        PostHog::new(&host, "phc_test", &Trust::default())
            .send_blocking(&[event], std::time::Duration::from_secs(5))
    );
    let (_, body) = Limit::of(std::time::Duration::from_secs(5)).recv(&received).unwrap();
    assert_eq!(body["batch"][0]["properties"]["source"], "weft-backend");
    assert_eq!(body["batch"][0]["properties"]["app"], "weft");
    assert_eq!(body["batch"][0]["properties"]["product"], "weft");
    let frames = &body["batch"][0]["properties"]["$exception_list"][0]["stacktrace"]["frames"];
    let frames = frames.as_array().expect("frames");
    assert!(!frames.is_empty());
    for frame in frames {
        assert_eq!(frame["platform"], "custom");
        assert_eq!(frame["lang"], LANG_RUST);
        assert!(frame["function"].as_str().is_some_and(|f| !f.is_empty()));
    }
}

#[tokio::test]
async fn a_5xx_answer_is_an_exception_labeled_weft_backend_naming_the_route_not_the_path() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    let app = Router::new()
        .route("/v1/projects/{name}", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/fine", get(|| async { StatusCode::OK }))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            report_server_errors::<crate::InMemory>,
        ))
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
    assert_cymbal_custom_frames(event, LANG_RUST);
}

#[tokio::test]
async fn a_5xx_on_a_matched_internal_route_keeps_the_axum_template_not_v1_star() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    let app = Router::new()
        .route("/v1/agent/routes", get(|| async { StatusCode::SERVICE_UNAVAILABLE }))
        .route("/v1/agent/jobs/{id}/renew", post(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            report_server_errors::<crate::InMemory>,
        ))
        .with_state(state);

    assert_eq!(
        status(&app, Request::builder().uri("/v1/agent/routes?server=srv_1").body(Body::empty()).unwrap())
            .await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let renew = Request::builder()
        .method(Method::POST)
        .uri("/v1/agent/jobs/job_secret/renew?lease=1")
        .body(Body::empty())
        .unwrap();
    assert_eq!(status(&app, renew).await, StatusCode::INTERNAL_SERVER_ERROR);

    let events = captured(&analytics).await;
    let errors = exceptions(&events);
    assert_eq!(errors.len(), 2, "{events:?}");
    assert_eq!(errors[0].properties["route"], "/v1/agent/routes");
    assert_eq!(errors[1].properties["route"], "/v1/agent/jobs/{id}/renew");
    let all = format!("{errors:?}");
    assert!(!all.contains("job_secret") && !all.contains("srv_1") && !all.contains("lease"), "{all}");
    for event in &errors {
        assert_cymbal_custom_frames(event, LANG_RUST);
    }
}

/// An outage of the database showed as `503` alone, and nobody could tell from it what had failed (decision 0244).
#[tokio::test]
async fn a_failure_in_the_database_is_reported_by_its_kind_and_never_in_its_words() {
    use crate::http::failure::Failure;
    use weft_contracts::ErrorCode;

    let analytics = RecordingAnalytics::default();
    let mut state = state().with_analytics(analytics.clone());
    state.database.trouble = Some(Arc::new(|said| match said {
        "jobs are unavailable: pool timed out at 10.0.0.7" => Trouble::NoConnectionGiven,
        _ => Trouble::Other,
    }));
    let failing = |said: String| get(move || async move { Failure::new(ErrorCode::Unavailable, said) });
    let app = Router::new()
        .route("/v1/agent/routes", failing("jobs are unavailable: pool timed out at 10.0.0.7".to_owned()))
        .route("/v1/webhooks/stripe", failing(PlanError::Busy.to_string()))
        .route("/v1/agent/claim", get(|| async { StatusCode::SERVICE_UNAVAILABLE }))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            report_server_errors::<crate::InMemory>,
        ))
        .with_state(state);
    for path in ["/v1/agent/routes", "/v1/webhooks/stripe", "/v1/agent/claim"] {
        let asked = Request::builder().uri(path).body(Body::empty()).unwrap();
        assert_eq!(status(&app, asked).await, StatusCode::SERVICE_UNAVAILABLE);
    }
    let events = captured(&analytics).await;
    let errors = exceptions(&events);
    let causes: Vec<_> = errors.iter().map(|event| event.properties["cause"].as_str()).collect();
    assert_eq!(causes, ["no_connection_given", "lock_not_had", "other"]);
    let message = errors[0].properties["$exception_message"].as_str();
    assert_eq!(message, "GET /v1/agent/routes answered 503: no_connection_given");
    assert!(!format!("{errors:?}").contains("10.0.0.7"), "{errors:?}");
}

#[tokio::test]
async fn an_unmatched_v1_path_still_falls_back_to_v1_star() {
    let analytics = RecordingAnalytics::default();
    let state = state().with_analytics(analytics.clone());
    // Outer `.layer` only: no MatchedPath, and the path is outside the public contract.
    let app = Router::new()
        .fallback(|| async { StatusCode::INTERNAL_SERVER_ERROR })
        .layer(axum::middleware::from_fn_with_state(state.clone(), report_server_errors::<crate::InMemory>))
        .with_state(state);
    let asked = Request::builder().uri("/v1/not-a-real-route/secret").body(Body::empty()).unwrap();
    assert_eq!(status(&app, asked).await, StatusCode::INTERNAL_SERVER_ERROR);
    let events = captured(&analytics).await;
    let errors = exceptions(&events);
    assert_eq!(errors.len(), 1, "{events:?}");
    assert_eq!(errors[0].properties["route"], "/v1/*");
    let all = format!("{:?}", errors[0]);
    assert!(!all.contains("secret"), "{all}");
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
    assert_cymbal_custom_frames(event, LANG_JAVASCRIPT);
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

#[tokio::test]
async fn one_visitor_s_errors_leave_another_s_alone() {
    let app = router(state());
    let from = |peer: &str, says: &str| {
        let mut request = posted(r#"{"type":"TypeError","message":"boom"}"#, Some("same-origin"));
        request.headers_mut().insert("x-forwarded-for", says.parse().unwrap());
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 40_000)));
        status(&app, request)
    };
    for n in 0..BROWSER_ERRORS.each {
        assert_eq!(from("203.0.113.7", &format!("198.51.100.{n}")).await, StatusCode::NO_CONTENT);
    }
    let refused = from("203.0.113.7", "198.51.100.200").await;
    assert_eq!(refused, StatusCode::TOO_MANY_REQUESTS, "whatever address it makes up");
    assert_eq!(from("203.0.113.8", "").await, StatusCode::NO_CONTENT, "another visitor's was refused");
}
