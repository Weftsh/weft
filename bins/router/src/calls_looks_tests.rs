//! Calls decided while another caller reads a change to the table (`specs/tla/TableLooks.tla`).

use std::sync::Arc;

use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::{Value, json};

use super::Caller;
use super::tests::{access_lines, answered, data, state};
use crate::RouterState;
use crate::crossing::Hopped;
use crate::state::tests::{once_another_has_read, waited_for, while_another_reads};

/// A call from production's web to api, made here or brought by the router of the server `from`.
fn called(state: &Arc<RouterState>, from: Option<&str>) -> (StatusCode, String) {
    let from = from.map(|id| Hopped { server: id.to_owned(), address: "10.0.0.2".parse().unwrap() });
    let mut request = Request::builder().uri("/orders").header("host", "api.internal");
    request = request.extension(Caller { revision: "rev_web_1".to_owned(), from });
    waited_for(answered(state, request.body(axum::body::Body::empty()).unwrap()))
}

/// The table before the change lacks the calling app, the one it calls, where that one is served, or the server the call
/// came from; the change has them all, and web's production on srv_b too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lets_in_a_call_that_a_change_another_caller_is_reading_lets_in() {
    let lacks_app = |revision: &'static str| {
        move |table: &mut Value| {
            table["calls"]["apps"].as_array_mut().unwrap().retain(|app| app["revision"] != revision);
        }
    };
    type Before = Box<dyn Fn(&mut Value)>;
    let before: [(Before, Option<&str>, StatusCode); 4] = [
        (Box::new(lacks_app("rev_web_1")), None, StatusCode::FORBIDDEN),
        (Box::new(lacks_app("rev_api_1")), None, StatusCode::SERVICE_UNAVAILABLE),
        (Box::new(|table| table["private"] = json!([])), Some("srv_b"), StatusCode::SERVICE_UNAVAILABLE),
        (
            Box::new(|table| table["calls"]["apps"][0]["also_on"] = json!([])),
            Some("srv_b"),
            StatusCode::FORBIDDEN,
        ),
    ];
    for (case, (lacks, from, refusal)) in before.into_iter().enumerate() {
        let dir = data(false).await;
        let routes = dir.path().join("routes.json");
        let mut table: Value = serde_json::from_slice(&std::fs::read(&routes).unwrap()).unwrap();
        table["calls"]["apps"][0]["also_on"] = json!(["srv_b"]);
        let mut old = table.clone();
        lacks(&mut old);
        std::fs::write(&routes, old.to_string()).unwrap();
        let state = state(&dir);
        assert_eq!(called(&state, from).0, refusal, "case {case}: by the table before");
        access_lines(&state);

        std::fs::write(&routes, table.to_string()).unwrap();
        let (status, said) = once_another_has_read(&state, || called(&state, from));
        assert_eq!(status, StatusCode::OK, "case {case}: {said}");
        let lines = access_lines(&state);
        assert!(lines.iter().all(|(_, line)| line.starts_with("allowed")), "case {case}: {lines:?}");
        let stranger = while_another_reads(&state, || called(&state, Some("srv_c")).0);
        assert_eq!(stranger, Some(StatusCode::FORBIDDEN), "case {case}: from a server no table has web on");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn counts_a_call_once_that_neither_the_table_nor_the_change_being_read_lets_in() {
    let dir = data(false).await;
    let routes = dir.path().join("routes.json");
    let mut table: Value = serde_json::from_slice(&std::fs::read(&routes).unwrap()).unwrap();
    table["calls"]["networks"] = json!([]);
    std::fs::write(&routes, table.to_string()).unwrap();
    let state = state(&dir);
    assert_eq!(called(&state, None).0, StatusCode::FORBIDDEN);
    table["forwarders"] = json!(["10.0.0.9"]);
    std::fs::write(&routes, table.to_string()).unwrap();
    assert_eq!(once_another_has_read(&state, || called(&state, None)).0, StatusCode::FORBIDDEN);
    let unchanged = while_another_reads(&state, || called(&state, None).0);
    assert_eq!(unchanged, Some(StatusCode::FORBIDDEN), "with no wait once it is read");
    let lines = access_lines(&state);
    assert!(lines.len() == 1 && lines[0].1.ends_with(": 3 requests"), "{lines:?}");
}
