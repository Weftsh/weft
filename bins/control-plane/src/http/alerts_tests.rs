//! The page a confirmation link opens (decision 0100), as a browser and a mail scanner that opens every link meet it:
//! opening it confirms nothing, only its Confirm button does, once; the page is kept from caches and its address,
//! which holds the token, from any site it links to.

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_fakes::MemoryMailer;

use super::router;
use super::tests::{authed, state};

/// What a browser gets for `request`: its status, headers and page.
async fn page(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (parts.status, parts.headers, String::from_utf8_lossy(&body).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn press_confirm(token: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/alerts/confirm")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("token={token}")))
        .unwrap()
}

/// A control plane that mails through `mailer`, with ops@example.com named: the token its link holds.
async fn named(mailer: &MemoryMailer) -> (Router, String) {
    let app = router(state().with_mailer(mailer.clone()));
    let (status, added) =
        authed(&app, Method::POST, "/v1/alerts", Some(json!({"address": "ops@example.com"}))).await;
    assert_eq!((status, &added["confirmed"]), (StatusCode::CREATED, &json!(false)), "{added}");
    let text = mailer.sent().pop().unwrap().text;
    let token = text.split_once("/alerts/confirm?token=").unwrap().1;
    (app, token.split_whitespace().next().unwrap().to_owned())
}

async fn confirmed(app: &Router) -> serde_json::Value {
    authed(app, Method::GET, "/v1/alerts", None).await.1[0]["confirmed_at"].clone()
}

fn kept_private(headers: &HeaderMap) {
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    assert_eq!(headers.get(header::REFERRER_POLICY).unwrap(), "no-referrer");
}

#[tokio::test]
async fn opening_the_link_confirms_nothing_and_pressing_confirm_does_once() {
    let mailer = MemoryMailer::default();
    let (app, token) = named(&mailer).await;
    let (status, headers, body) = page(&app, get(&format!("/alerts/confirm?token={token}"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    kept_private(&headers);
    assert!(body.contains("<strong>ops@example.com</strong>") && body.contains("method=\"post\""), "{body}");
    assert_eq!(confirmed(&app).await, json!(null), "opened twice by a scanner, still not confirmed");
    // As a browser sends it that is signed in to the control plane as well: a page that tells nobody its address has
    // no origin to name.
    let mut pressed = press_confirm(&token);
    pressed.headers_mut().insert(header::ORIGIN, "null".parse().unwrap());
    pressed.headers_mut().insert(header::COOKIE, "weft_session=wbt_test_token_000099".parse().unwrap());
    let (status, headers, body) = page(&app, pressed).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    kept_private(&headers);
    assert!(confirmed(&app).await.is_u64());
    let (status, _, again) = page(&app, press_confirm(&token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a link works once: {again}");
}

#[tokio::test]
async fn a_token_that_is_not_one_opens_nothing_and_is_never_shown_back() {
    let mailer = MemoryMailer::default();
    let (app, _) = named(&mailer).await;
    let forged = "%3Cscript%3Ealert(1)%3C%2Fscript%3E";
    let (status, headers, body) = page(&app, get(&format!("/alerts/confirm?token={forged}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    kept_private(&headers);
    assert!(!body.contains("<script>") && !body.contains("alert(1)"), "{body}");
    assert_eq!(page(&app, press_confirm(forged)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(confirmed(&app).await, json!(null));
}

#[tokio::test]
async fn a_control_plane_that_sends_no_mail_names_no_address() {
    let app = router(state());
    let (status, body) =
        authed(&app, Method::POST, "/v1/alerts", Some(json!({"address": "ops@example.com"}))).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.to_string().contains("this control plane sends no mail"), "{body}");
    assert_eq!(authed(&app, Method::GET, "/v1/alerts", None).await.1, json!([]));
}
