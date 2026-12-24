//! A moved app's visitors sent on between two of a team's routers over the channel between them (decision 0167): the
//! visitor arrives as who they are, and each way an app on the server the app left could name a visitor is tried as
//! that app would try it. Two routers, on 127.0.0.1 (the server the app left) and 127.0.0.2 (the one it moved to).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_testkit::TempDir;

use crate::crossing::tests::{API, HERE, THERE, WEB, called, calls, key, router_at, serve_there, server};
use crate::names::{HOP_PROTO, HOP_VISITOR};
use crate::{RouterState, router};

const HOST: &str = "shop.example.com";
const VISITOR: [u8; 4] = [198, 51, 100, 7];
/// Who an app on the server shop left names as the visitor, to be let past another project's firewall.
const NAMED: &str = "203.0.113.66";

/// shop's app: who it was told asked, over what, and any hop header it was sent.
async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let header =
            |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        format!("{} {} {}", header("x-forwarded-for"), header("x-forwarded-proto"), header(HOP_VISITOR))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A server's data: shop's route, with `moving` as this server's part in its move, the forwarders and the team's
/// routers (id, address, key) its table lists, and shop's app answering when it runs here.
async fn shop_on(
    moving: Option<Value>,
    forwarders: &[IpAddr],
    routers: &[(&str, IpAddr, &str)],
    runs: bool,
) -> TempDir {
    let dir = TempDir::new("router-hopped");
    told(&dir, moving, forwarders, routers);
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [], "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}}, "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    if runs {
        starts(&dir).await;
    }
    dir
}

/// shop's app starts on the server whose data is `dir`.
async fn starts(dir: &TempDir) {
    let upstreams = json!({"upstreams": {"prj_1/rev_1": app().await}, "generation": 1});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
}

/// The agent of the server whose data is `dir` writes the table it read, as `shop_on` has it.
fn told(dir: &TempDir, moving: Option<Value>, forwarders: &[IpAddr], routers: &[(&str, IpAddr, &str)]) {
    let mut route =
        json!({"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production"});
    if let Some(moving) = moving {
        route["moving"] = moving;
    }
    let routers: Vec<Value> = routers
        .iter()
        .map(|(id, address, key)| json!({"id": id, "address": address, "router_key": key}))
        .collect();
    let table = json!({"routes": [route], "forwarders": forwarders, "routers": routers});
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
}

/// A request for shop to `state`'s router from `from`, with `headers` as the one asking wrote them.
async fn visit(state: &Arc<RouterState>, from: SocketAddr, headers: &[(&str, &str)]) -> (StatusCode, String) {
    let mut request = Request::builder().uri("/").header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(from));
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// shop moved from here (srv_a) to there (srv_b): there's table names srv_a a forwarder when `forwards`, and each
/// lists the other's router by its key. Returns the router here and both servers' data.
async fn moved(forwards: bool) -> (Arc<RouterState>, TempDir, TempDir) {
    let (here_keys, there_keys) = (TempDir::new("router-hopped-keys"), TempDir::new("router-hopped-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_keys), key(&there_keys));
    let forwarders: &[IpAddr] = if forwards { &[HERE] } else { &[] };
    let there = shop_on(None, forwarders, &[("srv_a", HERE, &here_public)], true).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let forwarding = json!({"part": "forwarding", "id": "mov_1", "to": THERE});
    let here = shop_on(Some(forwarding), &[], &[("srv_b", THERE, &there_public)], false).await;
    (router_at(&here, port, Some(&here_key)), here, there)
}

#[tokio::test]
async fn a_moved_apps_visitor_reaches_it_over_the_channel_as_who_they_are() {
    let (here, _here, _there) = moved(true).await;
    let forged = [(HOP_VISITOR, NAMED), (HOP_PROTO, "https"), ("x-forwarded-for", NAMED)];
    let (status, told) = visit(&here, SocketAddr::from((VISITOR, 50_000)), &forged).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::OK, "198.51.100.7 http -"),
        "the visitor who connected, over what they asked over, and no hop header: never what they wrote"
    );
}

/// There's router goes by its table from before the switch, while here's has the switch already: it knows here's key
/// from the booking on, so it takes the request and holds it until the app is there. A table with another router's key
/// alone has it refuse the channel once the request is on its way, and the visitor gets a 502.
#[tokio::test]
async fn a_visitor_sent_on_before_the_new_server_has_read_the_switch_waits_and_is_answered() {
    let (here_keys, there_keys) = (TempDir::new("router-hopped-keys"), TempDir::new("router-hopped-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_keys), key(&there_keys));
    let part = |part: &str| Some(json!({"part": part, "id": "mov_1"}));
    let listed = [("srv_a", HERE, here_public.as_str())];
    let there = shop_on(part("arriving"), &[HERE], &listed, false).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let forwarding = json!({"part": "forwarding", "id": "mov_1", "to": THERE});
    let here = shop_on(Some(forwarding), &[], &[("srv_b", THERE, &there_public)], false).await;
    let router = router_at(&here, port, Some(&here_key));
    let waiting = tokio::spawn(async move { visit(&router, SocketAddr::from((VISITOR, 50_000)), &[]).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!waiting.is_finished(), "held there until the app has arrived: {:?}", waiting.await);
    told(&there, part("arrived"), &[HERE], &listed);
    starts(&there).await;
    let (status, told) = waiting.await.unwrap();
    assert_eq!((status, told.as_str()), (StatusCode::OK, "198.51.100.7 http -"));
}

#[tokio::test]
async fn an_app_on_the_server_an_app_left_names_no_visitor_by_that_servers_address() {
    let (_here, _here_dir, there) = moved(true).await;
    let there = Arc::new(RouterState::new(there.path()));
    let (status, told) = visit(&there, SocketAddr::new(HERE, 40_000), &[("x-forwarded-for", NAMED)]).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::OK, "127.0.0.1 http -"),
        "a server whose router has a key is believed over the channel alone"
    );
    let before_keys = shop_on(None, &[HERE], &[], true).await;
    let before_keys = Arc::new(RouterState::new(before_keys.path()));
    let (_, told) = visit(&before_keys, SocketAddr::new(HERE, 40_000), &[("x-forwarded-for", NAMED)]).await;
    assert_eq!(told, "203.0.113.66 http -", "one from before keys, by its address, as before");
}

#[tokio::test]
async fn a_server_that_forwards_nothing_here_names_no_visitor_over_the_channel() {
    let (here, _here, _there) = moved(false).await;
    let (status, told) = visit(&here, SocketAddr::from((VISITOR, 50_000)), &[]).await;
    assert_eq!(
        (status, told.trim_end()),
        (
            StatusCode::NOT_FOUND,
            "An app calls another as http://<project>.internal; shop.example.com is not such a name."
        ),
        "a server its table does not name a forwarder is taken at its word as a caller alone"
    );
}

/// An app on a server that forwards to another, because an app moved between them, calls an app there naming a
/// visitor: the call is a call, signed as its caller's, and the app it reaches is sent neither header.
#[tokio::test]
async fn a_call_naming_a_visitor_is_still_a_call_from_the_server_that_made_it() {
    let (here_keys, there_keys) = (TempDir::new("router-hopped-keys"), TempDir::new("router-hopped-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_keys), key(&there_keys));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    let there = server(&[], &[(API, "prj_api", "rev_api_1")], &calls("srv_a", "srv_b", &servers)).await;
    let table = there.path().join("routes.json");
    let mut written: Value = serde_json::from_slice(&std::fs::read(&table).unwrap()).unwrap();
    written["forwarders"] = json!([HERE]);
    std::fs::write(&table, written.to_string()).unwrap();
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &calls("srv_a", "srv_b", &servers)).await;
    let here = router_at(&here, port, Some(&here_key));
    let (status, told) = called(&here, &[(HOP_VISITOR, NAMED), (HOP_PROTO, "https")]).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    let [host, token, hop, from] = told.split(' ').collect::<Vec<_>>()[..] else { panic!("{told}") };
    assert_eq!((host, hop, from), (API, "-", "127.0.0.1"), "from the server that called, not {NAMED}");
    assert_ne!(token, "-", "signed as a call");
}
