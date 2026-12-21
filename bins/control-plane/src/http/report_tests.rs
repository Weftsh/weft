//! The report page (decision 0089) as a reporter's browser and a hostile one meet it: the form, its thanks, the form
//! again with what was wrong, everything sent echoed back escaped, and nothing at all on a control plane of one's own.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use super::router;
use super::tests::{authed, state};

/// What a browser gets for `request`: its status and its page.
async fn page(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

/// The form as a browser posts it, its fields already encoded.
fn posted(fields: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/report")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(fields.to_owned()))
        .unwrap()
}

/// A control plane open to sign-up, serving shop.
async fn open() -> Router {
    let mut state = state();
    state.open_sign_up = true;
    let app = router(state);
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    app
}

#[tokio::test]
async fn takes_no_reports_on_a_control_plane_closed_to_sign_up() {
    let app = router(state());
    assert_eq!(page(&app, get("/report")).await.0, StatusCode::NOT_FOUND);
    let fields = "address=https%3A%2F%2Fshop-1757ems0.weft.test%2F&reason=phishing";
    assert_eq!(page(&app, posted(fields)).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn takes_a_report_from_the_form_and_thanks_whoever_sent_it() {
    let app = open().await;
    let (status, form) =
        page(&app, get("/report?address=https%3A%2F%2Fshop-1757ems0.weft.test%2Flogin")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        form.contains(r#"value="https://shop-1757ems0.weft.test/login""#),
        "the link's address is filled in: {form}"
    );
    let fields = "address=https%3A%2F%2Fshop-1757ems0.weft.test%2Flogin&reason=phishing&details=My+bank%27s+page&contact=";
    let (status, thanks) = page(&app, posted(fields)).await;
    assert_eq!(status, StatusCode::OK, "{thanks}");
    assert!(thanks.contains("Thank you"), "{thanks}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    let report = &listed["reports"][0];
    assert_eq!(
        (&report["url"], &report["reason"]),
        (&json!("https://shop-1757ems0.weft.test/login"), &json!("phishing"))
    );
    assert_eq!(
        (&report["details"], &report["contact"]),
        (&json!("My bank's page"), &serde_json::Value::Null)
    );
    let dismiss = format!("/v1/abuse/reports/{}/dismiss", report["id"].as_str().unwrap());
    let (status, dismissed) = authed(&app, Method::POST, &dismiss, Some(json!({}))).await;
    assert_eq!((status, &dismissed["id"]), (StatusCode::OK, &report["id"]), "{dismissed}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    assert_eq!(listed["reports"], json!([]), "a dismissed report is closed");
}

#[tokio::test]
async fn shows_the_form_again_with_what_was_wrong_and_escapes_all_a_reporter_sent() {
    let app = open().await;
    let fields =
        "address=%22%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E&reason=phishing&details=%3Cimg+src%3Dx%3E";
    let (status, again) = page(&app, posted(fields)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{again}");
    assert!(again.contains(r#"role="alert""#), "it says what was wrong: {again}");
    assert!(!again.contains("<script>") && !again.contains("<img"), "nothing sent is markup: {again}");
    assert!(again.contains("&lt;script&gt;") && again.contains("&lt;img src=x&gt;"), "{again}");
    let (_, prefilled) = page(&app, get("/report?address=%22%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E")).await;
    assert!(!prefilled.contains("<script>"), "a link's address is not markup either: {prefilled}");
    let elsewhere = "address=https%3A%2F%2Fexample.com%2Flogin&reason=phishing";
    let (status, refused) = page(&app, posted(elsewhere)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(refused.contains("That address is not served here"), "{refused}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    assert_eq!(listed["reports"], json!([]), "nothing refused is kept");
}
