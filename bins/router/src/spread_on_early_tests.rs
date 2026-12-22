//! A visitor who reaches a spread a moment early: its build is not here yet, and the home cannot be sent a request
//! yet either, as its router does not take the channel yet or this router's table does not list its key yet. Each is
//! made late here, never by a busy machine, and the visitor is held until one of the app's servers can serve them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use weft_testkit::TempDir;

use super::tests::{HOST, UPTIME, VISITOR_AT, router_for, serve_at, shop_at, visit};
use crate::crossing::tests::{HERE, THERE, key};
use crate::{RouterState, router};

/// How late what is late here comes.
const LATE: Duration = Duration::from_millis(150);

/// The spread (srv_b, here), with no build of shop's, and the home (srv_a, there), which runs it.
struct Early {
    spread: Arc<RouterState>,
    spread_dir: TempDir,
    home: Arc<RouterState>,
    home_dir: TempDir,
    port: u16,
    _keys: [TempDir; 2],
}

/// The two servers, the home not listening yet, the spread waiting `waits` (a browser's, then anything else's).
async fn early(waits: (Duration, Duration)) -> Early {
    let (spread_keys, home_keys) = (TempDir::new("router-early-keys"), TempDir::new("router-early-keys"));
    let (spread_public, home_public) = (key(&spread_keys).1, key(&home_keys).1);
    let port = weft_testkit::free_port();
    let home_dir =
        shop_at(&[("srv_b", HERE, &[])], &[], &[("srv_b", HERE, &spread_public)], Some("srv_a")).await;
    let home = router_for(&home_dir, port, &home_keys);
    let spread_dir =
        shop_at(&[("srv_a", THERE, &["rev_1"])], &[], &[("srv_a", THERE, &home_public)], None).await;
    std::fs::remove_dir_all(spread_dir.path().join("builds")).unwrap();
    let spread = Arc::into_inner(router_for(&spread_dir, port, &spread_keys)).unwrap();
    let spread = Arc::new(spread.with_wake_waits(waits.0, waits.1));
    Early { spread, spread_dir, home, home_dir, port, _keys: [spread_keys, home_keys] }
}

/// Longer than anything here is late by: a wait that ends the test's own way fails it.
const LONG: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(5));

#[tokio::test]
async fn a_visitor_waits_for_the_home_whose_router_does_not_take_the_channel_yet() {
    let servers = early(LONG).await;
    let (home, home_dir, port) = (Arc::clone(&servers.home), servers.home_dir, servers.port);
    let listening = tokio::spawn(async move {
        tokio::time::sleep(LATE).await;
        serve_at(THERE, port, &home_dir, home).await;
        home_dir
    });
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[]).await;
    assert_eq!((status, told.as_str()), (StatusCode::OK, "srv_a 198.51.100.7 http -"));
    drop(listening.await.unwrap());
}

#[tokio::test]
async fn a_visitor_waits_for_the_table_that_lists_the_homes_key() {
    let servers = early(LONG).await;
    serve_at(THERE, servers.port, &servers.home_dir, Arc::clone(&servers.home)).await;
    let path = servers.spread_dir.path().join("routes.json");
    let whole = std::fs::read(&path).unwrap();
    let mut without: Value = serde_json::from_slice(&whole).unwrap();
    without.as_object_mut().unwrap().remove("routers").unwrap();
    crate::whole::write(&path, without.to_string().as_bytes()).unwrap();
    let listed = tokio::spawn(async move {
        tokio::time::sleep(LATE).await;
        crate::whole::write(&path, &whole).unwrap();
    });
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[]).await;
    assert_eq!((status, told.as_str()), (StatusCode::OK, "srv_a 198.51.100.7 http -"));
    listed.await.unwrap();
}

/// What `state` answers a visitor for shop who sends `headers`.
async fn answered(state: &Arc<RouterState>, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().uri("/").header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(VISITOR_AT));
    let (parts, body) = router(Arc::clone(state)).oneshot(request).await.unwrap().into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (parts.status, parts.headers, String::from_utf8_lossy(&body).into_owned())
}

/// The home never comes up: nobody is held past the wait a waking app has, each told to come back, and an uptime
/// check, which says how the app is now, is not held at all.
#[tokio::test]
async fn nobody_waits_longer_than_for_an_app_that_wakes() {
    let soon = Duration::from_millis(150);
    let (browsers, programs) = (early((soon, LONG.1)).await, early((LONG.0, soon)).await);
    let asked = Instant::now();
    let (status, headers, page) = answered(&browsers.spread, &[("accept", "text/html")]).await;
    assert_eq!((status, headers["retry-after"].to_str().unwrap()), (StatusCode::SERVICE_UNAVAILABLE, "2"));
    assert!(page.contains("Starting shop.example.com") && page.contains("http-equiv=\"refresh\""), "{page}");
    assert!((soon..LONG.1).contains(&asked.elapsed()), "a browser's wait: {:?}", asked.elapsed());
    let asked = Instant::now();
    let (status, headers, said) = answered(&programs.spread, &[]).await;
    assert_eq!((status, headers["retry-after"].to_str().unwrap()), (StatusCode::SERVICE_UNAVAILABLE, "2"));
    assert_eq!(said, "This app is starting: try again in a moment.\n");
    assert!((soon..LONG.0).contains(&asked.elapsed()), "a program's wait: {:?}", asked.elapsed());
    let asked = Instant::now();
    let (status, _, _) = answered(&browsers.spread, &[("user-agent", UPTIME)]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(asked.elapsed() < LONG.1, "held for {:?}", asked.elapsed());
}
