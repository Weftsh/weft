use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use serde_json::json;
use tower::ServiceExt as _;

use super::Answered::{Changed, Failed, Given, Nothing};
use super::{Words, given_to_the_one_waiting, note_words};

#[test]
fn a_deploy_that_wakes_the_claim_is_given_to_it_however_long_the_server_took() {
    // It was taken before the step looked, or after; the routing table may move in between.
    assert_eq!(given_to_the_one_waiting(&[Changed, Given], &[]), Some(Ok(())));
    assert_eq!(given_to_the_one_waiting(&[Changed], &[Given]), Some(Ok(())));
    assert_eq!(given_to_the_one_waiting(&[], &[Changed, Given, Nothing]), Some(Ok(())));
    // A hold that ran out before the deploy was asked for says nothing of it.
    assert_eq!(given_to_the_one_waiting(&[Nothing], &[Given]), Some(Ok(())));
}

#[test]
fn a_claim_that_waits_out_its_hold_fails_though_the_next_one_is_given_the_deploy() {
    let given = given_to_the_one_waiting(&[], &[Nothing, Given]);
    assert!(given.unwrap().unwrap_err().contains("did not wake it"));
    let given = given_to_the_one_waiting(&[Changed], &[Failed("503: busy".to_owned()), Given]);
    assert!(given.unwrap().unwrap_err().contains("503: busy"));
}

#[test]
fn a_claim_not_answered_yet_is_waited_for() {
    assert_eq!(given_to_the_one_waiting(&[Nothing], &[]), None);
    assert_eq!(given_to_the_one_waiting(&[], &[Changed]), None);
}

#[test]
fn what_a_server_says_is_answered_once_every_call_of_it_has_ended_and_the_last_had_an_answer() {
    let words = Words::default();
    assert!(words.answered("srv_1"), "it said nothing");
    let (first, second) = (words.begins("srv_1"), words.begins("srv_1"));
    assert!(words.answered("srv_2"), "another server's word is no matter");
    second.answer();
    assert!(!words.answered("srv_1"), "the first is still acted on");
    first.answer();
    assert!(words.answered("srv_1"));
    drop(words.begins("srv_1"));
    assert!(!words.answered("srv_1"), "its agent went before the answer");
    words.begins("srv_1").answer();
    assert!(words.answered("srv_1"));
}

#[tokio::test]
async fn a_word_is_under_way_until_the_control_plane_answers_it_and_a_failure_is_no_answer() {
    let words = Words::default();
    let report = json!({ "server": "srv_1", "apps": [], "tls": [] }).to_string();
    for (status, is_answered) in [(StatusCode::SERVICE_UNAVAILABLE, false), (StatusCode::OK, true)] {
        let (acting, kept) = (words.clone(), report.clone());
        let plane = Router::new().fallback(async move |body: String| {
            assert_eq!(body, kept, "the control plane reads the report whole");
            assert!(!acting.answered("srv_1"), "it is still acting on it");
            status
        });
        let plane = plane.layer(from_fn_with_state(words.clone(), note_words));
        let said = Request::post(weft_contracts::APPS_ROUTE.1).body(Body::from(report.clone())).unwrap();
        assert_eq!(plane.oneshot(said).await.unwrap().status(), status);
        assert_eq!(words.answered("srv_1"), is_answered);
    }
}
