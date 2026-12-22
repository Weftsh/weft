//! A request as it comes in, tried the way an attacker writes one: a `Host` that says two things, or a request line and
//! a `Host` that disagree, a tunnel past the router, or a `Connection` header that names what the router says.

use axum::body::Body;
use axum::extract::Request;
use axum::http::Version;
use http_body_util::BodyExt;
use serde_json::{Value, json};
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

/// A tunnel the router does not read would carry requests past the project's rate limit, its access log, its routes and
/// every header the router sets.
#[tokio::test]
async fn an_app_is_asked_to_switch_to_a_websocket_and_to_nothing_else() {
    let dir = data(&telling().await, &Value::Null);
    let router = listening(RouterState::new(dir.path())).await;
    let switch = |headers: &str| format!("GET /live HTTP/1.1\r\nhost: {SHOP}\r\n{headers}\r\n\r\n");
    for asked in [
        "connection: Upgrade, HTTP2-Settings\r\nupgrade: h2c\r\nhttp2-settings: AAMAAABkAAQAAP__",
        "connection: Upgrade\r\nupgrade: h2c, websocket",
        "connection: Upgrade\r\nupgrade: websocket\r\nupgrade: h2c",
        "connection: Upgrade\r\nupgrade: TLS/1.0",
        "connection: Upgrade\r\nupgrade: websocket/13",
        "connection: close\r\nupgrade: websocket",
    ] {
        let (answer, app) = visit(router, switch(asked).as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{asked}: {answer}");
        assert!(values(&app, "upgrade").is_empty(), "{asked} reached the app: {app}");
        assert!(values(&app, "http2-settings").is_empty(), "{asked} reached the app: {app}");
    }
    let (answer, app) = visit(router, switch("connection: Upgrade\r\nupgrade: WebSocket").as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 101"), "{answer}");
    assert_eq!(values(&app, "upgrade"), ["websocket"]);
}

/// Everything a request meets, a WebSocket's meets first.
#[tokio::test]
async fn a_websocket_meets_the_firewall_and_the_rate_limit_as_any_request_does() {
    let dir = data(&telling().await, &Value::Null);
    let ask = format!("GET / HTTP/1.1\r\nhost: {SHOP}\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n");
    for (wall, second) in [
        (json!({"project": "prj_1", "rules": [{"range": "127.0.0.77", "action": "block"}]}), "403"),
        (json!({"project": "prj_1", "rate_limit": {"requests": 1, "per_seconds": 60}}), "429"),
    ] {
        let path = dir.path().join("routes.json");
        let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        table["firewalls"] = json!([wall]);
        std::fs::write(&path, table.to_string()).unwrap();
        let router = listening(RouterState::new(dir.path())).await;
        let _first = visit(router, ask.as_bytes()).await;
        let (answer, _) = visit(router, ask.as_bytes()).await;
        assert!(answer.starts_with(&format!("HTTP/1.1 {second}")), "{answer}");
    }
}

/// What a prerendered function answers is every visitor's until it expires: one who named the header that says which
/// function to run in `Connection` would have its 404 kept for all of them.
#[tokio::test]
async fn no_visitors_connection_header_changes_what_is_kept_of_a_page_for_everyone() {
    let output = json!({
        "routes": [{"Route": {"src": "/page", "dest": "/page", "headers": [], "status": null, "methods": [],
                              "continue_after": false}}],
        "functions": ["page"], "prerenders": {"page": {"expiration": 60}}
    });
    let dir = data(&telling().await, &json!({"source": "BuildOutput", "output": output}));
    let address = listening(RouterState::new(dir.path())).await;
    let first = format!(
        "GET /page HTTP/1.1\r\nhost: {SHOP}\r\nconnection: x-weft-function, x-forwarded-host, host\r\n\r\n"
    );
    let next = format!("GET /page HTTP/1.1\r\nhost: {SHOP}\r\n\r\n");
    for (asked, found) in [(first, "MISS"), (next, "HIT")] {
        let (answer, app) = visit(address, asked.as_bytes()).await;
        assert_eq!(values(&answer, "x-vercel-cache"), [found], "{answer}");
        assert_eq!(values(&app, "x-weft-function"), ["page"], "the kept page was rendered by: {app}");
        assert_eq!(values(&app, "x-forwarded-host"), [SHOP], "{app}");
    }
}

/// A `GET` of `target` with each of `hosts` as a `Host` header.
fn asks(target: &str, hosts: &[&str]) -> String {
    let hosts: String = hosts.iter().map(|host| format!("host: {host}\r\n")).collect();
    format!("GET {target} HTTP/1.1\r\n{hosts}\r\n")
}
