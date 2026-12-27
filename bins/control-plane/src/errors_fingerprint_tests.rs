//! Which failures PostHog counts as one error: `$exception_fingerprint` of a 5xx, of a dashboard's report and of a
//! panic. With none sent, five reports of three failures were one error, and a fixed one opened again for another.

use std::collections::BTreeSet;

use axum::Router;
use axum::http::Method;
use axum::routing::post;
use serde_json::{Value, json};
use weft_adapter_fakes::RecordingAnalytics;

use super::tests::{captured, exceptions, posted, status};
use super::*;
use crate::http::router;
use crate::http::tests::state;

fn fingerprint(event: &Captured) -> String {
    let made = event
        .properties
        .get("$exception_fingerprint")
        .map(|made| made.as_str().to_owned())
        .unwrap_or_default();
    assert!(!made.is_empty(), "no fingerprint: {event:?}");
    made
}

/// A dashboard's files, with the pages `/`, `/project/` and `/servers/`.
fn dashboard() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-fingerprints-{}", std::process::id()));
    for page in ["", "project", "servers"] {
        std::fs::create_dir_all(dir.join(page)).unwrap();
        std::fs::write(dir.join(page).join("index.html"), "<h1>A page</h1>").unwrap();
    }
    dir
}

/// The fingerprint of each of `reports`, posted as the dashboard does.
async fn of_reports(reports: &[Value]) -> Vec<String> {
    let analytics = RecordingAnalytics::default();
    let mut state = state().with_analytics(analytics.clone());
    state.dashboard = Some(dashboard());
    let app = router(state);
    for report in reports {
        let taken = status(&app, posted(&report.to_string(), Some("same-origin"))).await;
        assert_eq!(taken, StatusCode::NO_CONTENT, "{report}");
    }
    let events = captured(&analytics).await;
    let made: Vec<_> = exceptions(&events).into_iter().map(fingerprint).collect();
    assert_eq!(made.len(), reports.len());
    made
}

fn refused(path: &str, status: u16, code: &str, message: &str) -> Value {
    json!({ "type": "ApiError", "message": message, "path": path, "status": status, "code": code })
}

fn thrown(kind: &str, message: &str) -> Value {
    json!({ "type": kind, "message": message, "path": "/project/" })
}

fn all_differ(made: &[String]) {
    assert_eq!(made.iter().collect::<BTreeSet<_>>().len(), made.len(), "{made:?}");
}

#[tokio::test]
async fn a_5xx_is_told_apart_by_its_method_route_status_and_cause() {
    let analytics = RecordingAnalytics::default();
    let mut state = state().with_analytics(analytics.clone());
    state.database.trouble = Some(Arc::new(|said| match said {
        "pool timed out for acme" | "pool timed out for shop" => Trouble::NoConnectionGiven,
        _ => Trouble::Other,
    }));
    // Answers with the status and the words it is asked with.
    let failing = || {
        post(|headers: HeaderMap| async move {
            let asked = |name: &str| headers[name].to_str().unwrap().to_owned();
            because(&asked("words"), StatusCode::from_bytes(asked("status").as_bytes()).unwrap())
        })
    };
    let app = Router::new()
        .route("/v1/agent/claim", failing())
        .route("/v1/agent/deliveries/claim", failing())
        .route("/v1/agent/jobs/{id}/renew", failing())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            report_server_errors::<crate::InMemory>,
        ))
        .with_state(state);
    for (path, code, words) in [
        ("/v1/agent/claim", "503", "pool timed out for acme"),
        ("/v1/agent/claim?server=srv_1", "503", "pool timed out for shop"),
        ("/v1/agent/deliveries/claim", "503", "pool timed out for acme"),
        ("/v1/agent/claim", "503", "gone"),
        ("/v1/agent/claim", "500", "gone"),
        ("/v1/agent/jobs/job_secret/renew", "503", "gone"),
    ] {
        let asked = Request::builder().method(Method::POST).uri(path);
        let asked = asked.header("status", code).header("words", words).body(axum::body::Body::empty());
        assert_eq!(status(&app, asked.unwrap()).await.as_str(), code);
    }
    let events = captured(&analytics).await;
    let made: Vec<_> = exceptions(&events).into_iter().map(fingerprint).collect();
    assert_eq!(made.len(), 6);
    assert_eq!(made[0], made[1], "the same failure twice");
    all_differ(&made[1..]);
    for held in ["acme", "shop", "srv_1", "job_secret", "gone"] {
        assert!(!made.iter().any(|one| one.contains(held)), "{held} is in {made:?}");
    }
}

#[tokio::test]
async fn a_refused_call_of_the_dashboard_is_told_apart_by_its_page_status_and_code() {
    let made = of_reports(&[
        refused("/project/?name=shop", 502, "internal", "the control plane did not answer (502)"),
        refused("/project/", 502, "internal", "no word from 10.0.0.7 for shop"),
        refused("/servers/", 502, "internal", "the control plane did not answer (502)"),
        refused("/project/", 503, "unavailable", "the control plane did not answer (503)"),
        refused("/project/", 503, "internal", "the control plane did not answer (503)"),
        refused("/project/", 0, "unreachable", "check your connection"),
        refused("/project/", 0, "broken_off", "check your connection"),
    ])
    .await;
    assert_eq!(made[0], made[1], "the same failure twice, whatever its words");
    all_differ(&made[1..]);
    for held in ["shop", "10.0.0.7", "?", "answer"] {
        assert!(!made.iter().any(|one| one.contains(held)), "{held} is in {made:?}");
    }
}

#[tokio::test]
async fn any_other_error_of_a_page_is_told_apart_by_its_type_and_its_words_but_not_their_digits() {
    let made = of_reports(&[
        thrown("TypeError", "row 7 of shop is undefined"),
        thrown("TypeError", "row 1204 of shop is undefined"),
        thrown("TypeError", "row 7 of shop is null"),
        thrown("RangeError", "row 7 of shop is undefined"),
    ])
    .await;
    assert_eq!(made[0], made[1], "only the digits differ");
    all_differ(&made[1..]);
    assert!(!made.iter().any(|one| one.contains("shop") || one.contains("row")), "{made:?}");
}

#[tokio::test]
async fn a_page_the_dashboard_does_not_have_is_not_named() {
    let at = |path: &str| json!({ "type": "TypeError", "message": "x is undefined", "path": path });
    let made =
        of_reports(&[at("/shop/"), at("/acme/secret"), at("/project"), at("/project/"), at("/")]).await;
    assert_eq!(made[0], made[1], "an address typed wrong is no page of its own");
    assert_eq!(made[2], made[3]);
    all_differ(&[made[0].clone(), made[2].clone(), made[4].clone()]);
    assert!(!made.iter().any(|one| one.contains("shop") || one.contains("acme")), "{made:?}");
}

#[tokio::test]
async fn a_code_is_held_to_its_length_and_an_older_dashboard_s_report_is_still_taken() {
    let long = "c".repeat(5000);
    let old = json!({ "type": "ApiError", "message": "not now", "stack": "", "path": "/servers/" });
    let made = of_reports(&[refused("/servers/", 503, &long, "not now"), old]).await;
    assert!(made[0].len() < 200, "{} long", made[0].len());
    all_differ(&made);
}

#[test]
fn a_panic_is_told_apart_by_its_place_and_never_by_its_words() {
    let at = |message: &str, place: &str| {
        fingerprint(&panic_captured(message, place, "worker", Timestamp::from_millis(0)))
    };
    let one = at("no row for shop", "bins/control-plane/src/edge.rs:12");
    assert_eq!(one, at("no row for acme", "bins/control-plane/src/edge.rs:12"));
    assert_ne!(one, at("no row for shop", "bins/control-plane/src/edge.rs:40"));
    assert_ne!(one, at("no row for shop", "bins/control-plane/src/names.rs:12"));
    assert!(!one.contains("shop"), "{one}");
}
