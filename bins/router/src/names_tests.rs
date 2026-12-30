//! Every header the platform alone says, sent by a visitor over each way in: none reaches the app as they wrote it, and
//! naming one in `Connection` takes nothing of the router's away.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::Version;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use weft_domain::IpNet;

use super::*;
use crate::told_app::{SHOP, VISITOR, data, listening, telling, values, visit};
use crate::{RouterState, router};

/// Names that begin as the table says are somebody's, one at least for each beginning.
const BEGUN: [&str; 9] = [
    "x-vercel-ip-country",
    "x-vercel-id",
    "x-vercel-oidc-token",
    "x-vercel-protection-bypass",
    "x-now-route-matches",
    "x-middleware-subrequest",
    "x-middleware-next",
    "x-forwarded-user",
    "x-forwarded-prefix",
];

/// Every name of the table, for a visitor to forge, and what the app is told instead: what the router knows, or nothing.
fn forged() -> Vec<(&'static str, Option<String>)> {
    for (start, _) in BEGINNING {
        assert!(BEGUN.iter().any(|name| name.starts_with(start)), "no name here begins with {start}");
    }
    let told = |(name, whose): (&'static str, Whose)| {
        let told = match name {
            FORWARDED_FOR | VERCEL_FORWARDED_FOR | REAL_IP => Some(VISITOR.to_string()),
            FORWARDED_HOST => Some(SHOP.to_owned()),
            FORWARDED_PROTO => Some("http".to_owned()),
            FORWARDED_PORT => Some("80".to_owned()),
            _ => None,
        };
        assert_eq!(told.is_some(), whose == Whose::Router, "what the app is told of {name}");
        (name, told)
    };
    NAMED.into_iter().map(told).chain(BEGUN.map(|name| (name, None))).collect()
}

/// Holds what the app was sent, in `app`, to what it is told of each name in place of the visitor's.
fn hold(app: &str, over: &str) {
    assert!(!app.contains("evil"), "over {over}, what the visitor forged reached the app: {app}");
    for (name, told) in forged() {
        assert_eq!(values(app, name), told.into_iter().collect::<Vec<_>>(), "{name}, over {over}");
    }
}

#[tokio::test]
async fn no_header_the_platform_alone_says_reaches_an_app_as_a_visitor_wrote_it() {
    let dir = data(&telling().await, &Value::Null);
    let address = listening(RouterState::new(dir.path())).await;
    let forged: String =
        forged().iter().map(|(name, _)| format!("{name}: evil\r\n{name}: evil-2\r\n")).collect();
    let http1 = format!("GET / HTTP/1.1\r\nhost: {SHOP}\r\n{forged}\r\n");
    hold(&visit(address, http1.as_bytes()).await.1, "HTTP/1.1");
    let socket = format!(
        "GET / HTTP/1.1\r\nhost: {SHOP}\r\n{forged}connection: upgrade\r\nupgrade: websocket\r\n\r\n"
    );
    let (answer, app) = visit(address, socket.as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 101"), "{answer}");
    hold(&app, "a WebSocket's request");
    // The router answers visitors in HTTP/1.1 alone; a request as HTTP/2 brings one is held to the same.
    let mut http2 = Request::builder().version(Version::HTTP_2).uri(format!("https://{SHOP}/"));
    for (name, _) in self::forged() {
        http2 = http2.header(name, "evil").header(name, "evil-2");
    }
    let mut http2 = http2.body(Body::empty()).unwrap();
    http2.extensions_mut().insert(ConnectInfo(SocketAddr::from((VISITOR, 50_000))));
    let state = Arc::new(RouterState::new(dir.path()));
    let answer = router(state).oneshot(http2).await.unwrap().into_body().collect().await.unwrap();
    hold(&String::from_utf8_lossy(&answer.to_bytes()), "HTTP/2");
}

#[tokio::test]
async fn naming_a_header_in_connection_takes_nothing_the_router_says_away() {
    let dir = data(&telling().await, &Value::Null);
    let address = listening(RouterState::new(dir.path())).await;
    let every: Vec<&str> = forged().into_iter().map(|(name, _)| name).chain(["host"]).collect();
    let every = every.join(", ");
    for switch in ["", "connection: upgrade\r\nupgrade: websocket\r\n"] {
        let asked = format!(
            "GET / HTTP/1.1\r\nhost: {SHOP}\r\nx-mine: 1\r\nconnection: {every}, x-mine\r\n{switch}\r\n"
        );
        let (_, app) = visit(address, asked.as_bytes()).await;
        hold(&app, "a Connection naming them all");
        assert_eq!(values(&app, "host"), [SHOP]);
        assert!(values(&app, "x-mine").is_empty(), "what is the connection's own goes no further: {app}");
    }
}

/// Behind a proxy the server trusts, its word on who the visitor is, and what it adds of its own, are the app's.
#[tokio::test]
async fn an_app_is_told_what_a_trusted_proxy_says_of_the_visitor_and_of_them_alone() {
    let dir = data(&telling().await, &Value::Null);
    let trusted = vec![IpNet::parse(&format!("{VISITOR}/32")).unwrap()];
    let address = listening(RouterState::new(dir.path()).with_trusted_proxies(trusted)).await;
    let asked = format!(
        "GET / HTTP/1.1\r\nhost: {SHOP}\r\nx-forwarded-for: 203.0.113.7, 198.51.100.4\r\nx-real-ip: 203.0.113.7\r\n\
         x-forwarded-user: octocat\r\nforwarded: for=203.0.113.7\r\nx-vercel-ip-country: ZZ\r\n\
         connection: x-forwarded-for\r\n\r\n"
    );
    let (_, app) = visit(address, asked.as_bytes()).await;
    for name in ["x-forwarded-for", "x-real-ip", "x-vercel-forwarded-for"] {
        assert_eq!(values(&app, name), ["198.51.100.4"], "{name}");
    }
    assert_eq!(values(&app, "x-forwarded-user"), ["octocat"], "the proxy's own word");
    assert!(values(&app, "forwarded").is_empty() && values(&app, "x-vercel-ip-country").is_empty(), "{app}");
}

/// Names that look like the platform's and are a caller's to send.
#[tokio::test]
async fn an_app_is_still_sent_what_a_caller_is_meant_to_send_it() {
    let dir = data(&telling().await, &Value::Null);
    let address = listening(RouterState::new(dir.path())).await;
    let theirs =
        ["x-vercel-signature", "x-middleware-prefetch", "x-nextjs-data", "x-weft-anything-else", "x-mine"];
    let sent: String = theirs.iter().map(|name| format!("{name}: 1\r\n")).collect();
    let (_, app) = visit(address, format!("GET / HTTP/1.1\r\nhost: {SHOP}\r\n{sent}\r\n").as_bytes()).await;
    for name in theirs {
        assert_eq!(values(&app, name), ["1"], "{name}");
    }
}

/// What a request keeps of `sent` on its way to the app, from a connection at `peer`.
async fn kept(state: RouterState, peer: &str, sent: &[(&str, &str)]) -> String {
    let mut request = Request::builder().uri("/").header("host", SHOP);
    for (name, value) in sent {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 50_000)));
    let answer = router(Arc::new(state)).oneshot(request).await.unwrap().into_body().collect().await.unwrap();
    String::from_utf8_lossy(&answer.to_bytes()).into_owned()
}

#[tokio::test]
async fn an_app_behind_cloudflare_is_sent_what_cloudflare_says_and_only_by_cloudflare() {
    let dir = data(&telling().await, &Value::Null);
    let says = [("cf-connecting-ip", "203.0.113.7"), ("cf-ipcountry", "SE"), ("x-real-ip", "203.0.113.7")];
    let app = kept(RouterState::new(dir.path()), "104.16.0.1", &says).await;
    assert_eq!(values(&app, "cf-connecting-ip"), ["203.0.113.7"]);
    assert_eq!(values(&app, "cf-ipcountry"), ["SE"]);
    assert_eq!(values(&app, "x-real-ip"), ["104.16.0.1"], "the address that asked, as for anyone's request");
    let app = kept(RouterState::new(dir.path()), "198.51.100.4", &says).await;
    assert!(values(&app, "cf-connecting-ip").is_empty() && values(&app, "cf-ipcountry").is_empty(), "{app}");
}

#[tokio::test]
async fn a_background_jobs_delivery_names_its_job_and_no_visitors_request_does() {
    let dir = data(&telling().await, &Value::Null);
    std::fs::write(dir.path().join(weft_contracts::LOCAL_KEY_FILE), "ours").unwrap();
    for (peer, key, told) in [
        ("127.0.0.1", "ours", vec!["job_1"]),
        ("127.0.0.1", "guessed", vec![]),
        ("203.0.113.7", "ours", vec![]),
    ] {
        let sent = [(LOCAL_KEY_HEADER, key), (JOB_ID, "job_1")];
        let app = kept(RouterState::new(dir.path()), peer, &sent).await;
        assert_eq!(values(&app, JOB_ID), told, "from {peer} with the key {key}");
        assert!(values(&app, LOCAL_KEY_HEADER).is_empty(), "{app}");
    }
}

/// A header the contract names is the platform's word to somebody. One the router or an app reads joins the table; those
/// of the control plane's own API are neither's.
#[test]
fn every_header_the_contract_names_has_its_place_in_the_table() {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/contracts/src");
    let mut named = Vec::new();
    for file in std::fs::read_dir(contracts).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap_or_default();
        let constants =
            text.lines().filter_map(|line| line.split_once("_HEADER: &str = \"")?.1.split('"').next());
        named.extend(constants.map(str::to_owned));
    }
    assert!(named.iter().any(|name| name == IDENTITY_HEADER), "read no header: {named:?}");
    let api = [
        weft_contracts::SERVER_KEY_HEADER,
        weft_contracts::IDEMPOTENCY_KEY_HEADER,
        weft_contracts::REPLAYED_HEADER,
        weft_contracts::TEAM_HEADER,
        weft_contracts::demo::OFFERED_HEADER,
    ];
    named.retain(|name| !api.contains(&name.as_str()) && whose(name).is_none());
    assert_eq!(named, [""; 0], "add each to `NAMED`, with whose word it is");
}
