//! In-app feedback endpoint tests: same-origin check, session auth, validation, size/rate limits, and
//! PostHog `weft_feedback_submitted` tagging (`product: weft`, `source: weft-frontend`, `surface: dashboard`).

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_fakes::RecordingAnalytics;
use weft_domain::{Captured, GitHubLogin, GitHubUser, TeamId};

use super::*;
use crate::http::router;
use crate::http::tests::{TOKEN, state};

async fn captured(analytics: &RecordingAnalytics) -> Vec<Captured> {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    analytics.captured()
}

fn post_feedback(
    body: &str,
    site: Option<&str>,
    cookie: Option<&str>,
    bearer: Option<&str>,
) -> Request<Body> {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(FEEDBACK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::HOST, "cp.weft.test");
    if let Some(site) = site {
        request = request.header("sec-fetch-site", site);
        // As a browser says it on every POST from the control plane's own page.
        if site == "same-origin" {
            request = request.header(header::ORIGIN, "http://cp.weft.test");
        }
    }
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(token) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    request.body(Body::from(body.to_owned())).unwrap()
}

async fn status(app: &Router, request: Request<Body>) -> StatusCode {
    app.clone().oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn signed_in_member_feedback_forwards_to_posthog_with_weft_tags_and_no_pii() {
    let analytics = RecordingAnalytics::default();
    let app_state = state().with_analytics(analytics.clone());
    let team = TeamId::first();
    let user = GitHubUser {
        id: 42,
        login: GitHubLogin::parse("octocat").unwrap(),
        name: Some("Octo Cat".to_owned()),
        orgs: BTreeSet::new(),
        teams: BTreeSet::new(),
        admin_of: BTreeSet::new(),
        created_at: None,
    };
    app_state.accounts().add_member(&team, "octocat").await.unwrap();
    let session = app_state.accounts().sign_in(user).await.unwrap();
    let known_by = app_state.analytics_id(&team);
    let app = router(app_state);

    let payload = json!({
        "category": "bug",
        "message": "  Deploy button clipped on mobile  ",
        "page": "/project/?token=secret#logs"
    })
    .to_string();
    let cookie = format!("{SESSION}={session}");
    assert_eq!(
        status(&app, post_feedback(&payload, Some("same-origin"), Some(&cookie), None)).await,
        StatusCode::NO_CONTENT
    );

    let events = captured(&analytics).await;
    let feedback: Vec<&Captured> = events.iter().filter(|e| e.event == EVENT_NAME).collect();
    assert_eq!(feedback.len(), 1);
    let event = feedback[0];
    assert_eq!(event.distinct_id, known_by.to_string());
    assert_eq!(event.properties["product"], "weft");
    assert_eq!(event.properties["source"], "weft-frontend");
    assert_eq!(event.properties["surface"], "dashboard");
    assert_eq!(event.properties["category"], "bug");
    assert_eq!(event.properties["message"], "Deploy button clipped on mobile");
    assert_eq!(event.properties["page"], "/project/");
    assert_eq!(event.properties["team"], known_by.to_string().as_str());
    assert_eq!(event.properties["by"], "member");
    // Decision 0028: never send a person's login, name, or address.
    assert!(
        !event.properties.values().any(|v| v.as_str().contains("octocat") || v.as_str().contains("Octo"))
    );
    assert!(!event.properties.values().any(|v| v.as_str().contains("secret")));
}

#[tokio::test]
async fn rejects_cross_origin_unauthenticated_oversized_and_malformed_requests() {
    let analytics = RecordingAnalytics::default();
    let app = router(state().with_analytics(analytics.clone()));
    let valid = json!({ "category": "idea", "message": "Add dark mode", "page": "/servers/" }).to_string();

    // Cross-site or missing origin -> 403
    assert_eq!(
        status(&app, post_feedback(&valid, Some("cross-site"), None, Some(TOKEN))).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(status(&app, post_feedback(&valid, None, None, Some(TOKEN))).await, StatusCode::FORBIDDEN);

    // Unauthenticated -> 401
    assert_eq!(
        status(&app, post_feedback(&valid, Some("same-origin"), None, None)).await,
        StatusCode::UNAUTHORIZED
    );

    // Oversized (> 8 KB) -> 413
    let huge = json!({ "category": "bug", "message": "x".repeat(9000), "page": "/" }).to_string();
    assert_eq!(
        status(&app, post_feedback(&huge, Some("same-origin"), None, Some(TOKEN))).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // Invalid category / empty message / invalid JSON -> 400
    let bad_cat = json!({ "category": "spam", "message": "hello", "page": "/" }).to_string();
    assert_eq!(
        status(&app, post_feedback(&bad_cat, Some("same-origin"), None, Some(TOKEN))).await,
        StatusCode::BAD_REQUEST
    );
    let empty_msg = json!({ "category": "other", "message": "   ", "page": "/" }).to_string();
    assert_eq!(
        status(&app, post_feedback(&empty_msg, Some("same-origin"), None, Some(TOKEN))).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(&app, post_feedback("{not json", Some("same-origin"), None, Some(TOKEN))).await,
        StatusCode::BAD_REQUEST
    );

    // None of the rejected requests emit a feedback event.
    assert!(captured(&analytics).await.iter().all(|e| e.event != EVENT_NAME));

    // Exceeding the per-minute quota returns 429 Too Many Requests.
    let mut saw_429 = false;
    for _ in 0..=SUBMISSIONS.each {
        if status(&app, post_feedback(&valid, Some("same-origin"), None, Some(TOKEN))).await
            == StatusCode::TOO_MANY_REQUESTS
        {
            saw_429 = true;
            break;
        }
    }
    assert!(saw_429, "expected 429 Too Many Requests once per-minute quota is exceeded");
}

#[tokio::test]
async fn one_person_s_feedback_leaves_another_s_alone() {
    let app_state = state();
    let mut tokens = Vec::new();
    for login in ["octocat", "monalisa"] {
        let (login, _) = app_state.accounts().add_member(&TeamId::first(), login).await.unwrap();
        let person = weft_testkit::github_account(&login);
        tokens.push(app_state.accounts().issue_token(&TeamId::first(), &person).await.unwrap().token);
    }
    let app = router(app_state);
    let valid = json!({ "category": "idea", "message": "Add dark mode", "page": "/" }).to_string();
    let send = |token: &str| status(&app, post_feedback(&valid, Some("same-origin"), None, Some(token)));
    for _ in 0..SUBMISSIONS.each {
        assert_eq!(send(&tokens[0]).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(send(&tokens[0]).await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(send(&tokens[1]).await, StatusCode::NO_CONTENT, "another person's was refused");
}
