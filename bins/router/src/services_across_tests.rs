//! An app's connections to a service on another of its team's servers: two routers, on 127.0.0.1 and 127.0.0.2, each
//! with its own key and the services its table lists, and no private network. web runs on srv_a (here), shop-db on
//! srv_b (there).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tower::ServiceExt;
use weft_contracts::{RouteEnvironment, SERVICE_PORTS_FILE, ServiceCallerPort};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::RouterState;
use crate::calls::Caller;
use crate::comes_to::DONE_WITHIN;
use crate::crossing::tests::{HERE, THERE, key, router_at, serve_there};
use crate::hop::HopKey;
use crate::services::tests::{closed, door, joined, listed, log, nothing_reaches, says_its_name, write};
use crate::services::{Door, LeadsTo, MOST};
use crate::state::tests::{once_another_has_read, while_another_reads};
use crate::waits::Waits;

/// What a server's table says: shop-db runs on srv_b, web's production is linked to it and may call from srv_a, and
/// the team's other server is `other` (id, address, key).
fn table((id, address, key): (&str, IpAddr, &str)) -> Value {
    let web = json!({"project": "prj_web", "environment": "production"});
    json!({
        "routes": [],
        "services": {
            "services": [{"id": "svc_db", "name": "shop-db", "port": 5432, "server": "srv_b", "links": [web]}],
            "callers": [{"project": "prj_web", "environment": "production", "servers": ["srv_a"]}],
            "servers": [{"id": id, "address": address, "router_key": key}]
        }
    })
}

/// The two servers. `there` answers on `port`.
struct Two {
    here: Arc<RouterState>,
    here_dir: TempDir,
    there: Arc<RouterState>,
    there_dir: TempDir,
    port: u16,
    /// The table of each.
    tables: (Value, Value),
}

/// The two, with shop-db listening at `service` there.
async fn two(service: SocketAddr) -> Two {
    let (here_dir, there_dir) = (TempDir::new("router-across"), TempDir::new("router-across"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let tables = (table(("srv_b", THERE, &there_public)), table(("srv_a", HERE, &here_public)));
    write(&here_dir, "routes.json", &tables.0);
    write(&there_dir, "routes.json", &tables.1);
    write(&there_dir, SERVICE_PORTS_FILE, &json!({"ports": {"svc_db": service.port()}}));
    let there = router_at(&there_dir, 1, Some(&there_key));
    let port = serve_there(&there_dir, Arc::clone(&there)).await;
    Two { here: router_at(&here_dir, port, Some(&here_key)), here_dir, there, there_dir, port, tables }
}

fn web() -> ServiceCallerPort {
    listed(1, "svc_db", "prj_web")
}

/// Holds a connection `state` takes for `of` to be closed with the one line that `why` is in.
async fn closed_saying(state: &Arc<RouterState>, of: ServiceCallerPort, why: &str, log: impl Fn() -> String) {
    let before = log().lines().count();
    let at = door(state, of).await;
    let took = closed(&mut TcpStream::connect(at).await.unwrap()).await;
    // ast-grep-ignore: test-limit-counts-a-halt -- time that ran: `closed` gives it by `Limit`.
    assert!(took < Duration::from_secs(10), "{took:?}");
    let said = log();
    let lines: Vec<&str> = said.lines().skip(before).filter(|line| line.contains("to a service")).collect();
    assert_eq!(lines.len(), 1, "{why}: {said}");
    let names = lines[0].contains("project=\"prj_web\"") && lines[0].contains("service=\"svc_db\"");
    assert!(lines[0].contains(why) && names, "not {why}: {lines:?}");
}

/// Passes on each connection to the port it returns, on 127.0.0.2, to `port` there, and keeps all that went by.
async fn wire(port: u16) -> (u16, Arc<Mutex<Vec<u8>>>) {
    let listener = TcpListener::bind((THERE, 0)).await.unwrap();
    let (at, went_by) = (listener.local_addr().unwrap().port(), Arc::<Mutex<Vec<u8>>>::default());
    let kept = Arc::clone(&went_by);
    tokio::spawn(async move {
        while let Ok((from, _)) = listener.accept().await {
            let to = TcpStream::connect((THERE, port)).await.unwrap();
            let ((from_read, from_write), (to_read, to_write)) = (from.into_split(), to.into_split());
            for (mut read, mut write) in [(from_read, to_write), (to_read, from_write)] {
                let kept = Arc::clone(&kept);
                tokio::spawn(async move {
                    let mut some = vec![0; 16 * 1024];
                    while let Ok(n @ 1..) = read.read(&mut some).await {
                        kept.lock().unwrap().extend_from_slice(&some[..n]);
                        write.write_all(&some[..n]).await.unwrap();
                    }
                    let _gone = write.shutdown().await;
                });
            }
        }
    });
    (at, went_by)
}

#[tokio::test]
async fn passes_on_every_byte_each_way_and_none_of_them_in_the_clear() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let two = two(service.local_addr().unwrap()).await;
    let (wire, went_by) = wire(two.port).await;
    let here = router_at(&two.here_dir, wire, Some(&key(&two.here_dir).0));
    let at = door(&here, web()).await;
    let secret = b"password=hunter2 ";
    let sent: Vec<u8> = secret.iter().copied().cycle().take(1 << 20).collect();
    // Whoever is done first, the other's bytes still come, all of them.
    for app_first in [true, false] {
        let mut app = TcpStream::connect(at).await.unwrap();
        let (mut db, _) =
            Limit::of(DONE_WITHIN).wait_for(service.accept()).await.expect("it never came").unwrap();
        let mut ends = if app_first { (&mut app, &mut db) } else { (&mut db, &mut app) };
        for _ in 0..2 {
            let (from, to) = (&mut ends.0, &mut ends.1);
            let mut heard = Vec::new();
            let sending = async {
                from.write_all(&sent).await.unwrap();
                from.shutdown().await.unwrap();
            };
            let limit = Limit::of(DONE_WITHIN);
            let (_, read) = tokio::join!(sending, limit.wait_for(to.read_to_end(&mut heard)));
            read.unwrap().unwrap();
            assert!(heard == sent, "{} bytes came, changed or not all", heard.len());
            ends = (ends.1, ends.0);
        }
    }
    let went_by = went_by.lock().unwrap();
    assert!(went_by.len() > 4 * sent.len(), "it went another way: {} bytes", went_by.len());
    for clear in [&secret[..], b"svc_db", b"prj_web"] {
        assert!(!went_by.windows(clear.len()).any(|bytes| bytes == clear), "{clear:?} went by in the clear");
    }
    for state in [&here, &two.there] {
        assert!(state.access.closed(u64::MAX).is_empty(), "no project's access log counts them");
    }
}

/// The other end goes by its own table, whatever the one here says (`FromItsOwnRouter` and `OnlyWhereNamed` in
/// `specs/tla/CallsAcross.tla`).
#[tokio::test]
async fn the_other_end_decides_again_by_its_own_table_and_never_sends_it_on() {
    let db = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut two = two(db.local_addr().unwrap()).await;
    let (log, _kept) = log(&two.here_dir);
    let preview = json!({"project": "prj_web", "environment": "preview"});
    let ends = two.tables.0["services"]["services"][0]["links"].as_array_mut().unwrap();
    ends.push(preview.clone());
    write(&two.here_dir, "routes.json", &two.tables.0);
    let asks_as_preview = ServiceCallerPort { environment: RouteEnvironment::Preview, ..web() };
    let not_linked = "the app's project is not linked to it";
    closed_saying(&two.here, asks_as_preview, not_linked, &log).await;
    let there = |change: &dyn Fn(&mut Value)| {
        let mut table = two.tables.1.clone();
        change(&mut table["services"]);
        write(&two.there_dir, "routes.json", &table);
    };
    there(&|services| services["services"][0]["links"] = json!([preview]));
    closed_saying(&two.here, web(), not_linked, &log).await;
    there(&|services| services["services"] = json!([]));
    closed_saying(&two.here, web(), not_linked, &log).await;
    let not_from = "the app's project may not call it from that server";
    // One that production may call from is none that a preview may.
    for callers in [
        json!([]),
        json!([{"project": "prj_web", "environment": "production", "servers": ["srv_c"]},
                                      {"project": "prj_web", "environment": "preview", "servers": ["srv_a"]},
                                      {"project": "prj_api", "environment": "production", "servers": ["srv_a"]}]),
    ] {
        there(&|services| services["callers"] = callers.clone());
        closed_saying(&two.here, web(), not_from, &log).await;
    }
    // srv_c has a router that would take it, and is sent nothing.
    let third = TcpListener::bind((THERE, 0)).await.unwrap();
    there(&|services| {
        services["services"][0]["server"] = "srv_c".into();
        let router_key = services["servers"][0]["router_key"].clone();
        let on = json!({"id": "srv_c", "address": "127.0.0.3", "router_key": router_key});
        services["servers"].as_array_mut().unwrap().push(on);
    });
    closed_saying(&two.here, web(), "it runs on another server", &log).await;
    there(&|_| {});
    write(&two.there_dir, SERVICE_PORTS_FILE, &json!({}));
    closed_saying(&two.here, web(), "it does not listen on this server", &log).await;
    for service in [&db, &third] {
        nothing_reaches(service, "none of them went any further").await;
    }
}

/// One that lists no server of the team, as an earlier release does for a team with no network, and one that lists
/// another than this.
#[tokio::test]
async fn a_router_that_does_not_list_this_one_turns_the_channel_away_and_may_be_an_earlier_one() {
    let mut two = two(says_its_name("db ").await).await;
    let (log, _kept) = log(&two.here_dir);
    let another = key(&TempDir::new("router-across-another")).1;
    for servers in [json!([]), json!([{"id": "srv_a", "address": HERE, "router_key": another}])] {
        two.tables.1["services"]["servers"] = servers;
        write(&two.there_dir, "routes.json", &two.tables.1);
        closed_saying(&two.here, web(), "turned the channel away, and may have to be updated", &log).await;
        assert!(!log().contains("cannot be reached"), "{}", log());
    }
}

/// One of an earlier release takes the channel for a call by an app it does not know.
#[tokio::test]
async fn a_router_that_takes_the_channel_and_not_this_has_to_be_updated() {
    let two = two(says_its_name("db ").await).await;
    let (log, _kept) = log(&two.here_dir);
    let hop = HopKey::of(&key(&two.there_dir).0).unwrap();
    let here = weft_adapter_crypto::ed25519_spki(&key(&two.here_dir).1).unwrap();
    let takes = tokio_rustls::TlsAcceptor::from(Arc::new(hop.server(vec![here]).unwrap()));
    let earlier = TcpListener::bind((THERE, 0)).await.unwrap();
    let port = earlier.local_addr().unwrap().port();
    let app = crate::router(Arc::clone(&two.there));
    tokio::spawn(async move {
        let stream = takes.accept(earlier.accept().await.unwrap().0).await.unwrap();
        let answers = hyper::service::service_fn(move |request: hyper::Request<hyper::body::Incoming>| {
            let mut request = request.map(Body::new);
            request.extensions_mut().insert(Caller { revision: String::new(), from: None });
            app.clone().oneshot(request)
        });
        let served =
            hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), answers);
        served.await.unwrap();
    });
    let here = router_at(&two.here_dir, port, Some(&key(&two.here_dir).0));
    closed_saying(&here, web(), "the server it runs on has to be updated", &log).await;
}

#[tokio::test]
async fn closes_within_ten_seconds_what_no_router_or_no_key_can_be_reached_for() {
    let mut two = two(says_its_name("db ").await).await;
    let (log, _kept) = log(&two.here_dir);
    let own = key(&two.here_dir).0;
    // One takes the connection and says nothing, as a server that hangs does.
    let (silent, gone) = (TcpListener::bind((HERE, 0)).await.unwrap(), weft_testkit::closed_port());
    let mut at_here = two.tables.0.clone();
    at_here["services"]["servers"][0]["address"] = json!(HERE);
    write(&two.here_dir, "routes.json", &at_here);
    assert!(Waits::REAL.connect < Duration::from_secs(10));
    for port in [silent.local_addr().unwrap().port(), gone.address().port()] {
        let here = Arc::into_inner(router_at(&two.here_dir, port, Some(&own))).unwrap();
        let here = Arc::new(here.with_waits(Duration::from_millis(300)));
        closed_saying(&here, web(), "the server it runs on cannot be reached", &log).await;
    }
    closed_saying(&router_at(&two.here_dir, 1, None), web(), "has no key", &log).await;
    two.tables.0["services"]["servers"][0]["router_key"] = key(&two.here_dir).1.into();
    write(&two.here_dir, "routes.json", &two.tables.0);
    closed_saying(&two.here, web(), "proved itself with another key", &log).await;
    // The control plane lists no server that has said no key, so nothing says that this one is another.
    two.tables.0["services"]["servers"] = json!([]);
    write(&two.here_dir, "routes.json", &two.tables.0);
    closed_saying(&two.here, web(), "no other that runs it has said its router's key", &log).await;
}

#[tokio::test]
async fn an_unlink_either_end_reads_ends_it_within_five_seconds_and_an_idle_one_goes_on() {
    let unlinked = async |ends_there: bool, list: &str| {
        let two = two(says_its_name("db ").await).await;
        let ends = [(&two.here_dir, &two.tables.0), (&two.there_dir, &two.tables.1)];
        let (dir, mut table) = (ends[usize::from(ends_there)].0, ends[usize::from(ends_there)].1.clone());
        let mut idle = joined(door(&two.here, web()).await).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- a time in which it must not be closed.
        let early = timeout(Duration::from_millis(2500), idle.read(&mut [0; 1])).await;
        assert!(early.is_err(), "an idle one is kept: {early:?}");
        *table.pointer_mut(list).unwrap() = json!([]);
        write(dir, "routes.json", &table);
        let took = closed(&mut idle).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- time that ran: `closed` gives it by `Limit`.
        assert!(took < Duration::from_secs(5), "{took:?} without {list}, there: {ends_there}");
    };
    let links = "/services/services/0/links";
    tokio::join!(unlinked(false, links), unlinked(true, links), unlinked(true, "/services/callers"));
}

/// A server that goes away says nothing: without this, an idle connection to it would be held for ever.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn both_ends_ask_whether_the_other_is_still_there() {
    let two = two(says_its_name("db ").await).await;
    let _open = joined(door(&two.here, web()).await).await;
    let port = format!(":{:04X}", two.port);
    // Of each: its own address, the other's, its state (01: joined), its queues, and which timer runs (02: keepalive).
    let asking = async || {
        let sockets = std::fs::read_to_string("/proc/net/tcp").unwrap();
        let ends = sockets.lines().map(|line| line.split_whitespace().collect::<Vec<_>>());
        let ends = ends.filter(|of| of[3] == "01" && (of[1].ends_with(&port) || of[2].ends_with(&port)));
        ends.filter(|of| of[5].starts_with("02:")).count()
    };
    crate::comes_to::comes_to(DONE_WITHIN, "both ends asking", asking, |ends| *ends == 2).await;
}

#[tokio::test]
async fn one_app_has_500_open_at_once_across_servers_too() {
    crate::serving::raise_open_files();
    let two = two(says_its_name("db ").await).await;
    let (log, _kept) = log(&two.here_dir);
    let at = door(&two.here, web()).await;
    let mut open = Vec::new();
    for _ in 0..MOST {
        open.push(joined(at).await);
    }
    closed(&mut TcpStream::connect(at).await.unwrap()).await;
    assert!(log().contains("the app has as many open as one may"), "{}", log());
    joined(door(&two.here, ServiceCallerPort { revision: "rev_web_2".to_owned(), ..web() }).await).await;
}

/// What a request with `also`, asking for shop-db as a router does, is answered on the channel from here to there.
async fn asked_on_the_channel(two: &Two, also: &[(&str, &str)]) -> StatusCode {
    let spki = weft_adapter_crypto::ed25519_spki(&key(&two.there_dir).1).unwrap();
    let mut sender = two.here.forwarder.connect_hop(THERE, spki, &Waits::GIVEN).await.unwrap();
    let mut request = asking(&web()).unwrap();
    for (name, value) in also {
        request.headers_mut().insert(name.parse::<axum::http::HeaderName>().unwrap(), value.parse().unwrap());
    }
    sender.send_request(request).await.unwrap().status()
}

/// The router of an earlier release sends on what an app or a visitor wrote in a header it does not know, for the host
/// they asked for and, from 0.1.11 on, always beside a hop header of its own: each alone says that no router asks.
#[tokio::test]
async fn what_an_app_or_a_visitor_has_a_router_send_on_is_never_taken_for_a_router_asking() {
    let db = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let two = two(db.local_addr().unwrap()).await;
    for also in [
        (HOP_CALLER, "rev_web_1"),
        (HOP_VISITOR, "198.51.100.7"),
        (HOP_PROTO, "https"),
        ("host", "api.weft.test"),
    ] {
        let status = asked_on_the_channel(&two, &[also]).await;
        assert!(status.is_client_error(), "{also:?}: {status}");
    }
    nothing_reaches(&db, "nothing of it reached the service").await;
    assert_eq!(asked_on_the_channel(&two, &[]).await, StatusCode::SWITCHING_PROTOCOLS);
}

#[tokio::test]
async fn a_visitor_or_an_app_that_asks_as_a_router_does_asks_for_an_unknown_name() {
    let db = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let two = two(db.local_addr().unwrap()).await;
    let asked = async |mut request: Request, caller: Option<&str>| {
        if let Some(revision) = caller {
            request.extensions_mut().insert(Caller { revision: revision.to_owned(), from: None });
        }
        let answer = crate::router(Arc::clone(&two.there)).oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        (parts.status, body.replace(HOP_NAME, "<name>").replace("no-such.weft.internal", "<name>"))
    };
    for caller in [None, Some("rev_web_1")] {
        let unknown = Request::builder().uri("/").header("host", "no-such.weft.internal").body(Body::empty());
        let unknown = asked(unknown.unwrap(), caller).await;
        assert_eq!(unknown.0, StatusCode::NOT_FOUND, "{unknown:?}");
        assert_eq!(asked(asking(&web()).unwrap(), caller).await, unknown, "asked by {caller:?}");
    }
    nothing_reaches(&db, "nothing of it reached the service").await;
}

/// `ListedNeverClosed` and `StrangersClosed` (`specs/tla/TableLooks.tla`), where the service runs.
#[test]
fn a_server_that_a_change_another_caller_is_reading_adds_is_waited_for_and_one_it_takes_away_is_gone() {
    let dir = TempDir::new("router-across-looks");
    let lists = table(("srv_a", HERE, "ed25519:00"));
    let mut without = lists.clone();
    without["services"]["callers"] = json!([]);
    write(&dir, "routes.json", &without);
    write(&dir, SERVICE_PORTS_FILE, &json!({"ports": {"svc_db": 5432}}));
    let state = Arc::new(RouterState::new(dir.path()));
    let asks = |from: &str| Door::new(Arc::clone(&state), web(), Some(from.to_owned()));
    let (from_a, from_c) = (asks("srv_a"), asks("srv_c"));
    let refused = from_a.leads_to().unwrap_err();
    write(&dir, "routes.json", &lists);
    assert_eq!(once_another_has_read(&state, || from_a.leads_to()), Ok(LeadsTo::Here(5432)));
    assert_eq!(
        while_another_reads(&state, || from_c.leads_to()),
        Some(Err(refused)),
        "no wait once it is read"
    );
    write(&dir, "routes.json", &without);
    assert_eq!(once_another_has_read(&state, || from_a.leads_to()), Err(refused));
}
