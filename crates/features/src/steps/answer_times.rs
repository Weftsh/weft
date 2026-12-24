//! `answer-times.feature`: what an answer says of how long it took, and what PostHog is told of it.

use axum::http::HeaderMap;
use cucumber::{then, when};
use tower::ServiceExt;

use crate::world::{TOKEN, Weft};

/// The whole milliseconds the answer took and waited for the database, and the statements it ran, as its header says.
fn told(headers: &HeaderMap) -> Option<[u64; 3]> {
    let said = headers.get("server-timing")?.to_str().unwrap();
    let said = said.strip_prefix("total;dur=").unwrap().strip_suffix(" statements\"").unwrap();
    let (total, rest) = said.split_once(", db;dur=").unwrap();
    let (database, statements) = rest.split_once(";desc=\"").unwrap();
    let whole = |ms: &str| format!("{:.0}", ms.parse::<f64>().unwrap()).parse().unwrap();
    Some([whole(total), whole(database), statements.parse().unwrap()])
}

#[when(regex = r"^a program with (my|no) token asks for `(\S+)`$")]
async fn asks(world: &mut Weft, whose: String, path: String) {
    let state = *world.control_plane.clone().expect("the control plane is not running");
    let mut request = axum::http::Request::builder().uri(path);
    if whose == "my" {
        request = request.header("authorization", format!("Bearer {TOKEN}"));
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let answer = weft_control_plane::router(state).oneshot(request).await.unwrap();
    world.answer_times = told(answer.headers());
}

#[then("the answer says how long it took and how long it waited for the database")]
fn says_how_long(world: &mut Weft) {
    let [total, database, statements] = world.answer_times.expect("the answer does not say how long it took");
    assert!(total >= database, "{total} ms in all, {database} ms of it for {statements} statements");
}

#[then("the answer does not say how long it took")]
fn says_nothing(world: &mut Weft) {
    assert_eq!(world.answer_times, None);
}

#[then(regex = r#"^PostHog has "([^"]+)" with the times the answer says$"#)]
async fn posthog_has_the_times(world: &mut Weft, event: String) {
    let [total, database, statements] = world.answer_times.expect("the answer does not say how long it took");
    let sent = world.errors.event(&event).await;
    assert_eq!((sent.numbers["database_ms"], sent.numbers["database_statements"]), (database, statements));
    // The header says tenths, the event whole milliseconds of the same time.
    assert!(sent.numbers["took_ms"].abs_diff(total) <= 1, "{total} ms: {sent:?}");
}
