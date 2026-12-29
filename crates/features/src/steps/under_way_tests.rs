use std::time::Duration;

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::http::Request;
use axum::middleware::from_fn_with_state;
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::{UnderWay, note, waiting};

fn request() -> Request<Body> {
    Request::builder().uri("/").body(Body::empty()).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_request_sent_on_is_said_to_wait_at_both_servers_the_one_it_got_to_last() {
    let (first, second) = (UnderWay::default(), UnderWay::default());
    let said = || waiting([("srv_1", &first), ("srv_2", &second)]);
    assert_eq!(said(), "none waits at a server");
    let at_first = first.asked();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let never = Router::new().fallback(std::future::pending::<()>);
    let never = never.layer(from_fn_with_state(second.clone(), note));
    let sent_on = tokio::spawn(never.oneshot(request()));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(said(), "the last has waited 61.5 s at srv_1, of which 60.0 s at srv_2");
    // Whoever sent it on has gone.
    sent_on.abort();
    assert!(sent_on.await.unwrap_err().is_cancelled());
    assert_eq!(said(), "the last has waited 61.5 s at srv_1");
    drop(at_first);
    assert_eq!(said(), "none waits at a server");
}

#[tokio::test(start_paused = true)]
async fn a_request_waits_until_its_answer_has_gone_back_whole() {
    let at = UnderWay::default();
    let app = Router::new().fallback(|| async { "hello" }).layer(from_fn_with_state(at.clone(), note));
    let answer = app.oneshot(request()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(waiting([("srv_1", &at)]), "the last has waited 2.0 s at srv_1");
    // With no length it would go out in chunks, as the real router's answer does not.
    assert_eq!(answer.body().size_hint().exact(), Some(5));
    assert_eq!(answer.into_body().collect().await.unwrap().to_bytes(), "hello");
    assert_eq!(waiting([("srv_1", &at)]), "none waits at a server");
}
