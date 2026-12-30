//! When the App's events are asked for, and that the list of them is what the webhook acts on. What the log says is
//! `specs/features/github-app.feature`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::{FakeGitHubApp, MemoryInstallations, TestMessageAuth};
use weft_ports::MessageAuth;

use super::*;
use crate::http::tests::state;

/// How often GitHub was asked by a loop that ran for `time`, and never ended by itself.
async fn asked_within(time: Duration, app: FakeGitHubApp) -> usize {
    let app = Arc::new(app);
    let state = state().with_github_app(Arc::clone(&app), MemoryInstallations::default());
    // ast-grep-ignore: test-limit-counts-a-halt (it is to run out, on its callers' paused clock)
    let ended = tokio::time::timeout(time, run(state)).await;
    assert!(ended.is_err(), "the loop ended by itself, which stops the control plane");
    app.times_asked_for_events()
}

#[tokio::test(start_paused = true)]
async fn asks_as_it_starts_and_a_day_later_also_after_a_refusal() {
    let second = Duration::from_secs(1);
    let refusing = || {
        let app = FakeGitHubApp::default();
        app.withhold_events(GitHubError::Unavailable("GitHub answered 502 to /app".to_owned()));
        app
    };
    for app in [FakeGitHubApp::default, refusing] {
        assert_eq!(asked_within(second, app()).await, 1, "as it starts");
        assert_eq!(asked_within(EVERY - second, app()).await, 1, "and not again the same day");
        assert_eq!(asked_within(EVERY + second, app()).await, 2, "but a day later");
        assert_eq!(asked_within(EVERY * 2 + second, app()).await, 3, "and every day after");
    }
}

#[tokio::test]
async fn says_nothing_without_an_app() {
    assert_eq!(pass(&state()).await, None);
}

/// What the webhook answers to a delivery of `event` whose body no event has: an event it acts on is refused as not
/// one GitHub sends, and any other is ignored by name.
async fn delivered(event: &str) -> (StatusCode, String) {
    let auth = TestMessageAuth::new("the webhook secret");
    let tag: String = auth.sign(b"{}").iter().map(|b| format!("{b:02x}")).collect();
    let request = Request::post("/v1/webhooks/github")
        .header("x-github-event", event)
        .header("x-hub-signature-256", format!("sha256={tag}"))
        .body(Body::from("{}"))
        .unwrap();
    let response = crate::router(state().with_github_webhook(auth)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn the_webhook_acts_on_every_event_the_app_must_be_sent() {
    for event in NEEDED {
        let (status, answer) = delivered(event).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{event}: {answer}");
    }
    let (status, answer) = delivered("issues").await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    assert!(answer.contains("ignored"), "{answer}");
}
