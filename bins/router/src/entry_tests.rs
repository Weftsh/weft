//! A request as it comes in, tried the way an attacker writes one: a `Host` that says two things, or a request line and
//! a `Host` that disagree.

use axum::body::Body;
use axum::extract::Request;
use axum::http::Version;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use crate::told_app::{SHOP, data, listening, telling, values, visit};
use crate::{RouterState, router};

#[tokio::test]
async fn an_app_is_sent_the_host_that_was_routed_or_the_request_is_refused() {
    let dir = data(&telling().await, &Value::Null);
    let router = listening(RouterState::new(dir.path())).await;
    for (sent, told) in [
        (vec!["shop.weft.test"], "shop.weft.test"),
        (vec!["Shop.Weft.Test:8080"], "shop.weft.test:8080"),
        (vec!["shop.weft.test:"], "shop.weft.test"),
    ] {
        let (answer, app) = visit(router, asks("/", &sent).as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{sent:?}: {answer}");
        assert_eq!(values(&app, "host"), [told], "{sent:?}");
    }
    let forged = [
        vec!["shop.weft.test:x@evil.example"],
        vec!["shop.weft.test:@evil.example"],
        vec!["shop.weft.test:80:x"],
        vec!["shop.weft.test:80@evil.example"],
        vec!["shop.weft.test:+80"],
        vec!["shop.weft.test:99999"],
        vec!["shop.weft.test/evil"],
        vec!["shop.weft.test, evil.example"],
        vec!["shop.weft.test", "evil.example"],
        vec!["evil.example", "shop.weft.test"],
        vec!["shop.weft.test", "shop.weft.test"],
        vec![""],
        vec![],
    ];
    for sent in forged {
        let (answer, app) = visit(router, asks("/", &sent).as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{sent:?} was answered {answer}");
        assert!(values(&app, "host").is_empty(), "{sent:?} reached the app: {app}");
    }
    // A name no app has is no app's, written as it may be.
    for sent in ["shop.weft.test.", "127.0.0.1:8080", "[::1]:8080"] {
        let (answer, _) = visit(router, asks("/", &[sent]).as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 404"), "{sent}: {answer}");
    }
}

#[tokio::test]
async fn a_request_line_that_names_another_host_than_its_host_header_is_refused() {
    let dir = data(&telling().await, &Value::Null);
    let router = listening(RouterState::new(dir.path())).await;
    let (answer, app) = visit(router, asks("http://shop.weft.test/cart?x=1", &[SHOP]).as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "a proxy's way of asking: {answer}");
    assert!(app.starts_with("GET /cart?x=1 HTTP/1.1"), "{app}");
    for line in ["http://evil.example/", "http://shop.weft.test:81/", "http://shop.weft.test@evil.example/"] {
        let (answer, _) = visit(router, asks(line, &[SHOP]).as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{line} was answered {answer}");
    }
}

#[tokio::test]
async fn a_visitor_whose_request_line_alone_names_the_host_is_served_and_the_app_is_told_it() {
    let dir = data(&telling().await, &Value::Null);
    let request = Request::builder().version(Version::HTTP_2).uri("https://shop.weft.test/cart");
    let answer = router(std::sync::Arc::new(RouterState::new(dir.path())))
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let app = answer.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(values(&String::from_utf8_lossy(&app), "host"), [SHOP]);
}

#[tokio::test]
async fn is_no_proxy_to_anywhere() {
    let dir = data(&telling().await, &Value::Null);
    let router = listening(RouterState::new(dir.path())).await;
    let tunnel = format!("CONNECT {SHOP}:80 HTTP/1.1\r\nhost: {SHOP}:80\r\n\r\n");
    let (answer, body) = visit(router, tunnel.as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 405"), "{answer}");
    assert!(!body.contains("host: "), "the app was asked: {body}");
}

/// A `GET` of `target` with each of `hosts` as a `Host` header.
fn asks(target: &str, hosts: &[&str]) -> String {
    let hosts: String = hosts.iter().map(|host| format!("host: {host}\r\n")).collect();
    format!("GET {target} HTTP/1.1\r\n{hosts}\r\n")
}
