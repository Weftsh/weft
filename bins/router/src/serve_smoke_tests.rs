//! The server's own smoke test of a preview, and its screenshot (decision 0084), tried the way an attacker would: a
//! grant from elsewhere, for another host, run out or forged, and a cookie a visitor sends to an app.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::HmacSha256;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{
    BYPASS_COOKIE, BYPASS_HEADER, PENDING_COOKIE, PREVIEW_COOKIE, SHARE_COOKIE, SMOKE_COOKIE,
    SMOKE_GRANT_PURPOSE, smoke_grant,
};
use weft_ports::MessageAuth;
use weft_testkit::TempDir;

use crate::{RouterState, router};

const KEY: &str = "4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee12";
const HOST: &str = "x--shop.preview.test";
const NOW_SECONDS: u64 = 1_000_000;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n a picture";

/// An app that answers with the cookies it was sent, and the bypass token when it was sent one.
async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let cookies = request.headers().get("cookie").and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        let bypass = request.headers().get(BYPASS_HEADER).map(|token| format!(" and bypass {token:?}"));
        format!("the app, sent cookies {cookies}{}", bypass.unwrap_or_default())
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// `prj_shop`: a preview on HOST behind sign-in (`rev_1`, with a screenshot) and an open production (`rev_2`), both
/// served by the app, with `firewall` if it is not null.
async fn data(firewall: Value) -> TempDir {
    let dir = TempDir::new("router-smoke");
    let mut routes = json!({
        "routes": [
            {"host": HOST, "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": "y--shop.preview.test", "project": "prj_shop", "revision": "rev_1", "environment": "preview"},
            {"host": "shop.weft.test", "project": "prj_shop", "revision": "rev_2", "environment": "production"}
        ],
        "sign_in": {"url": "http://cp.test", "key": "unused", "members": ["octocat"]}
    });
    if !firewall.is_null() {
        routes["firewalls"] = json!([firewall]);
    }
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    let app = app().await;
    for revision in ["rev_1", "rev_2"] {
        std::fs::create_dir_all(dir.path().join(format!("builds/prj_shop/{revision}"))).unwrap();
        std::fs::write(dir.path().join(format!("builds/prj_shop/{revision}.deploy.json")), spec.to_string())
            .unwrap();
    }
    let upstreams = json!({"upstreams": {"prj_shop/rev_1": app, "prj_shop/rev_2": app}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    std::fs::write(dir.path().join(weft_contracts::LOCAL_KEY_FILE), format!("{KEY}\n")).unwrap();
    std::fs::create_dir_all(dir.path().join("screenshots/rev_1")).unwrap();
    std::fs::write(dir.path().join(format!("screenshots/rev_1/{TOKEN}.png")), PICTURE).unwrap();
    dir
}

/// A grant for `host` until `until`, made with `key` as the agent makes one.
fn grant(key: &str, host: &str, until: u64) -> String {
    smoke_grant(host, until, |message| HmacSha256::derived_from(key, SMOKE_GRANT_PURPOSE).sign(message))
}

/// One request to `host` from a connection at `peer`.
async fn send(
    dir: &TempDir,
    (method, host, path): (Method, &str, &str),
    peer: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 50_000)));
    let state = RouterState::new(dir.path()).with_clock(ManualClock::at(NOW_SECONDS * 1_000));
    let response = router(Arc::new(state)).oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.into_body().collect().await.unwrap().to_bytes().to_vec())
}

async fn get(
    dir: &TempDir,
    path: &str,
    peer: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let (status, headers, body) = send(dir, (Method::GET, HOST, path), peer, headers).await;
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn the_servers_own_browser_keeps_its_grant_in_a_cookie_and_gets_past_sign_in_with_it() {
    let dir = data(Value::Null).await;
    let grant = grant(KEY, HOST, NOW_SECONDS + 120);
    let (status, headers, _) = get(&dir, &format!("/about?x=1&weft-smoke={grant}"), "127.0.0.1", &[]).await;
    assert_eq!((status, headers["location"].to_str().unwrap()), (StatusCode::SEE_OTHER, "/about?x=1"));
    let elsewhere = format!("//evil.example/about?weft-smoke={grant}");
    let (_, sent, _) = get(&dir, &elsewhere, "127.0.0.1", &[]).await;
    assert_eq!(sent["location"], "/evil.example/about", "a path on this host, never another host");
    let cookie = headers["set-cookie"].to_str().unwrap();
    assert!(cookie.starts_with(&format!("weft_smoke={grant}; Path=/; Max-Age=120; HttpOnly")), "{cookie}");
    let sent = format!("theme=dark; weft_smoke={grant}");
    let (status, _, body) = get(&dir, "/about?x=1", "127.0.0.1", &[("cookie", &sent)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "the app, sent cookies theme=dark"));
}

#[tokio::test]
async fn a_grant_from_elsewhere_for_another_host_run_out_or_forged_opens_nothing() {
    let dir = data(Value::Null).await;
    let good = grant(KEY, HOST, NOW_SECONDS + 120);
    let other_key = KEY.replace("c0ffee", "decade");
    for (peer, grant, why) in [
        ("203.0.113.7", good.clone(), "a good grant from another address"),
        ("127.0.0.1", grant(KEY, "y--shop.preview.test", NOW_SECONDS + 120), "another host's"),
        ("127.0.0.1", grant(KEY, HOST, NOW_SECONDS - 1), "one that ran out"),
        ("127.0.0.1", grant(KEY, HOST, NOW_SECONDS + 3_600), "one that holds longer than any is made for"),
        ("127.0.0.1", grant(&other_key, HOST, NOW_SECONDS + 120), "one made with another key"),
        (
            "127.0.0.1",
            grant(KEY, HOST, NOW_SECONDS + 120)
                .replace(&format!("{}.", NOW_SECONDS + 120), &format!("{}.", NOW_SECONDS + 119)),
            "one whose time was changed",
        ),
    ] {
        let cookie = format!("weft_smoke={grant}");
        let (status, _, body) = get(&dir, "/", peer, &[("cookie", &cookie)]).await;
        assert!(status != StatusCode::OK && !body.contains("the app"), "{why}: {status} {body}");
        let (status, headers, _) = get(&dir, &format!("/?weft-smoke={grant}"), peer, &[]).await;
        let kept =
            headers.get_all("set-cookie").iter().any(|c| c.to_str().unwrap().starts_with("weft_smoke="));
        assert!(status != StatusCode::OK && !kept, "{why}: {status} {headers:?}");
    }
}

#[tokio::test]
async fn an_app_never_sees_the_grants_cookie_whoever_sends_it() {
    let dir = data(Value::Null).await;
    let sent = "weft_smoke=1.00; theme=dark";
    let (status, _, body) =
        send(&dir, (Method::GET, "shop.weft.test", "/"), "203.0.113.7", &[("cookie", sent)]).await;
    assert_eq!(
        (status, String::from_utf8_lossy(&body).as_ref()),
        (StatusCode::OK, "the app, sent cookies theme=dark")
    );
    for only in ["weft_smoke=1.00", "__Host-weft_smoke=1.00"] {
        let (_, _, body) =
            send(&dir, (Method::GET, "shop.weft.test", "/"), "203.0.113.7", &[("cookie", only)]).await;
        assert_eq!(String::from_utf8_lossy(&body), "the app, sent cookies -", "{only}");
    }
}

/// What lets a browser or a program into a preview is Weft's, and an app that saw it could open the project's others.
#[tokio::test]
async fn an_app_never_sees_any_cookie_or_token_that_opens_a_preview() {
    let dir = data(Value::Null).await;
    let shop = (Method::GET, "shop.weft.test", "/");
    for name in [PREVIEW_COOKIE, PENDING_COOKIE, SHARE_COOKIE, BYPASS_COOKIE, SMOKE_COOKIE] {
        for name in [name.to_owned(), format!("__Host-{name}")] {
            let sent = format!("theme=dark; {name}=a-secret; lang=en");
            let (status, _, body) = send(&dir, shop.clone(), "203.0.113.7", &[("cookie", &sent)]).await;
            let body = String::from_utf8_lossy(&body);
            assert_eq!(
                (status, &*body),
                (StatusCode::OK, "the app, sent cookies theme=dark; lang=en"),
                "{name}"
            );
        }
    }
    let (status, _, body) = send(&dir, shop, "203.0.113.7", &[(BYPASS_HEADER, "wbt_a_secret")]).await;
    assert_eq!(
        (status, &*String::from_utf8_lossy(&body)),
        (StatusCode::OK, "the app, sent cookies -"),
        "{BYPASS_HEADER}"
    );
}

#[tokio::test]
async fn a_screenshot_opens_on_its_own_host_without_sign_in_and_only_there() {
    let dir = data(Value::Null).await;
    let path = format!("/_weft/screenshots/{TOKEN}.png");
    let (status, headers, body) = send(&dir, (Method::GET, HOST, &path), "140.82.112.1", &[]).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, PICTURE));
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let (status, _, body) = send(&dir, (Method::HEAD, HOST, &path), "140.82.112.1", &[]).await;
    assert_eq!((status, body.len()), (StatusCode::OK, 0));
    let other = "/_weft/screenshots/ffffffffffffffffffffffffffffffff.png";
    assert_eq!(get(&dir, other, "140.82.112.1", &[]).await.0, StatusCode::NOT_FOUND);
    // Production serves another deployment, which has no pictures; nothing else of the preview opens unsigned.
    let (status, _, _) = send(&dir, (Method::GET, "shop.weft.test", &path), "140.82.112.1", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for unsigned in [
        format!("/_weft/screenshots/{TOKEN}.png/x"),
        format!("/_weft/screenshots/../{TOKEN}.png"),
        "/".into(),
    ] {
        let (status, _, body) = get(&dir, &unsigned, "140.82.112.1", &[]).await;
        assert!(status != StatusCode::OK && !body.contains("the app"), "{unsigned}: {status}");
    }
}

#[tokio::test]
async fn the_projects_firewall_holds_for_its_screenshots_too() {
    let dir =
        data(json!({"project": "prj_shop", "rules": [{"range": "140.82.112.0/20", "action": "block"}]}))
            .await;
    let path = format!("/_weft/screenshots/{TOKEN}.png");
    assert_eq!(send(&dir, (Method::GET, HOST, &path), "140.82.112.1", &[]).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send(&dir, (Method::GET, HOST, &path), "198.51.100.1", &[]).await.0, StatusCode::OK);
}
