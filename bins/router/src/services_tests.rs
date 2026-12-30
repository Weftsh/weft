//! An app's connections to its services, on real sockets: joined whole while the table links the two, and closed with a
//! line that says why otherwise.

use std::net::SocketAddr;
use std::sync::Arc;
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

use super::{Door, LeadsTo, MOST, NOT_LINKED, accept};
use crate::RouterState;
use crate::calls::Caller;
use crate::comes_to::DONE_WITHIN;
use crate::state::tests::{once_another_has_read, while_another_reads};

/// web's production is linked to a database and a key-value store here, and to a database on another server.
fn table() -> Value {
    let links = json!([{"project": "prj_web", "environment": "production"}]);
    let service = |id: &str, name: &str, server: &str| json!({"id": id, "name": name, "port": 5432, "server": server, "links": links});
    json!({
        "routes": [],
        "services": {
            "services": [service("svc_db", "shop-db", "srv_a"), service("svc_kv", "shop-kv", "srv_a"),
                         service("svc_far", "far-db", "srv_b")],
            "servers": [{"id": "srv_b", "address": "10.0.0.2", "router_key": "ed25519:00"}]
        }
    })
}

pub(crate) fn write(dir: &TempDir, file: &str, value: &Value) {
    crate::whole::write(&dir.path().join(file), value.to_string().as_bytes()).unwrap();
}

/// A router's data for that table, each of `services` listening where it says.
pub(crate) fn server(services: &[(&str, SocketAddr)]) -> TempDir {
    let dir = TempDir::new("router-services");
    write(&dir, "routes.json", &table());
    let ports: serde_json::Map<String, Value> =
        services.iter().map(|(id, at)| ((*id).to_owned(), at.port().into())).collect();
    write(&dir, SERVICE_PORTS_FILE, &json!({ "ports": ports }));
    dir
}

/// The port production's app of `project` reaches `service` on.
pub(crate) fn listed(port: u16, service: &str, project: &str) -> ServiceCallerPort {
    ServiceCallerPort {
        port,
        service: service.to_owned(),
        project: project.to_owned(),
        environment: RouteEnvironment::Production,
        revision: "rev_web_1".to_owned(),
    }
}

/// A service that says `name` to whoever connects, then sends back what it is sent.
pub(crate) async fn says_its_name(name: &'static str) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                stream.write_all(name.as_bytes()).await.unwrap();
                let (mut from, mut to) = stream.split();
                let _gone = tokio::io::copy(&mut from, &mut to).await;
            });
        }
    });
    at
}

fn state(dir: &TempDir) -> Arc<RouterState> {
    Arc::new(RouterState::new(dir.path()))
}

/// Where the router takes connections as `of` says.
pub(crate) async fn door(state: &Arc<RouterState>, of: ServiceCallerPort) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(accept(listener, Arc::clone(state), of));
    at
}

/// A connection to `at` that has been told `db `, so is joined.
pub(crate) async fn joined(at: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(at).await.unwrap();
    let mut said = [0; 3];
    Limit::of(DONE_WITHIN).wait_for(stream.read_exact(&mut said)).await.unwrap().unwrap();
    assert_eq!(&said, b"db ");
    stream
}

/// Waits for `stream` to be closed, having been sent nothing: how long that took, in time that ran.
pub(crate) async fn closed(stream: &mut TcpStream) -> Duration {
    let limit = Limit::of(DONE_WITHIN);
    let read = limit.wait_for(stream.read(&mut [0; 1])).await.expect("held open");
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
    limit.ran()
}

/// Holds that nobody connects to `service` for a moment.
pub(crate) async fn nothing_reaches(service: &TcpListener, why: &str) {
    // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which nothing may come.
    let reached = timeout(Duration::from_millis(100), service.accept()).await;
    assert!(reached.is_err(), "{why}");
}

/// Keeps what this thread, which runs all of a test, writes to the log.
pub(crate) fn log(dir: &TempDir) -> (impl Fn() -> String, tracing::subscriber::DefaultGuard) {
    let path = dir.path().join("log");
    let file = Arc::new(std::fs::File::create(&path).unwrap());
    let log = tracing_subscriber::fmt().with_ansi(false).with_writer(file).finish();
    (move || std::fs::read_to_string(&path).unwrap(), weft_testkit::heard_while_kept(log))
}

#[tokio::test]
async fn passes_on_every_byte_and_that_one_side_is_done_while_the_other_is_not() {
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = server(&[("svc_db", service.local_addr().unwrap())]);
    let state = state(&dir);
    let at = door(&state, listed(1, "svc_db", "prj_web")).await;
    let sent: Vec<u8> = (0..=255).cycle().take(1 << 20).collect();
    // Whoever is done first, the other's bytes still come, all of them.
    for app_first in [true, false] {
        let mut app = TcpStream::connect(at).await.unwrap();
        let (mut db, _) = service.accept().await.unwrap();
        let (first, second) = if app_first { (&mut app, &mut db) } else { (&mut db, &mut app) };
        let (mut heard, mut answer) = (Vec::new(), Vec::new());
        let sending = async {
            first.write_all(&sent).await.unwrap();
            first.shutdown().await.unwrap();
        };
        let (_, read) = tokio::join!(sending, second.read_to_end(&mut heard));
        read.unwrap();
        assert!(heard == sent, "the service or the app got {} bytes, changed or not all", heard.len());
        let answering = async {
            second.write_all(&sent).await.unwrap();
            second.shutdown().await.unwrap();
        };
        let (_, read) = tokio::join!(answering, first.read_to_end(&mut answer));
        read.unwrap();
        assert!(answer == sent, "after it was done, {} bytes came back", answer.len());
    }
    assert!(state.access.closed(u64::MAX).is_empty(), "no project's access log counts them");
}

#[tokio::test]
async fn closes_what_the_table_does_not_link_and_what_leads_nowhere_and_says_why() {
    let db = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = db.local_addr().unwrap();
    let refuses = weft_testkit::closed_port();
    // The stale port of a service that runs elsewhere is not gone by.
    let dir = server(&[("svc_db", at), ("svc_far", at), ("svc_kv", refuses.address())]);
    // One in an environment this release does not know is no link for an app in another it does not know.
    let mut table = table();
    let links = table["services"]["services"][0]["links"].as_array_mut().unwrap();
    links.push(json!({"project": "prj_web", "environment": "staging"}));
    write(&dir, "routes.json", &table);
    let (state, (log, _kept)) = (state(&dir), log(&dir));
    let in_a = |environment| ServiceCallerPort { environment, ..listed(1, "svc_db", "prj_web") };
    let not_linked = "the app's project is not linked to it";
    let not_listening = "it does not listen on this server";
    for (of, why) in [
        (listed(1, "svc_db", "prj_admin"), not_linked),
        (in_a(RouteEnvironment::Preview), not_linked),
        (in_a(RouteEnvironment::Unknown), not_linked),
        (listed(1, "svc_gone", "prj_web"), not_linked),
        (listed(1, "svc_far", "prj_web"), "it runs on another server"),
        (listed(1, "svc_kv", "prj_web"), not_listening),
    ] {
        let said_before = log().lines().count();
        let door = door(&state, of.clone()).await;
        for _again in 0..3 {
            closed(&mut TcpStream::connect(door).await.unwrap()).await;
        }
        let said = log();
        let lines: Vec<&str> = said.lines().skip(said_before).collect();
        assert_eq!(lines.len(), 1, "once a minute, however often it asks: {lines:?}");
        let names = [format!("project=\"{}\"", of.project), format!("service=\"{}\"", of.service)];
        assert!(
            lines[0].contains(&format!("error=\"{why}")) && names.iter().all(|name| lines[0].contains(name)),
            "{lines:?}"
        );
    }
    write(&dir, SERVICE_PORTS_FILE, &json!({}));
    let door = door(&state, listed(1, "svc_db", "prj_web")).await;
    closed(&mut TcpStream::connect(door).await.unwrap()).await;
    assert!(log().lines().last().unwrap().contains(not_listening), "a service that ended: {}", log());
    nothing_reaches(&db, "none of them reached a service").await;
    assert!(state.access.closed(u64::MAX).is_empty(), "no project's access log counts them");
}

#[tokio::test]
async fn ends_open_connections_within_five_seconds_of_an_unlink_or_a_delete_and_no_idle_one_before() {
    let dir = server(&[("svc_db", says_its_name("db ").await)]);
    let state = state(&dir);
    let at = door(&state, listed(1, "svc_db", "prj_web")).await;
    let mut unlinked = table();
    unlinked["services"]["services"][0]["links"] = json!([{"project": "prj_web", "environment": "preview"}]);
    let mut deleted = table();
    deleted["services"]["services"].as_array_mut().unwrap().remove(0);
    for change in [unlinked, deleted, json!({"routes": []})] {
        write(&dir, "routes.json", &table());
        let mut idle = joined(at).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- a time in which it must not be closed.
        let early = timeout(Duration::from_millis(2500), idle.read(&mut [0; 1])).await;
        assert!(early.is_err(), "an idle one is kept: {early:?}");
        write(&dir, "routes.json", &change);
        let took = closed(&mut idle).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- time that ran: `closed` gives it by `Limit`.
        assert!(took < Duration::from_secs(5), "{took:?} after {change}");
    }
}

#[tokio::test]
async fn refuses_an_app_its_next_connection_once_500_are_open_and_no_other_app_one() {
    crate::serving::raise_open_files();
    let dir = server(&[("svc_db", says_its_name("db ").await)]);
    let (state, (log, _kept)) = (state(&dir), log(&dir));
    let at = door(&state, listed(1, "svc_db", "prj_web")).await;
    let another = ServiceCallerPort { revision: "rev_web_2".to_owned(), ..listed(2, "svc_db", "prj_web") };
    let another = door(&state, another).await;
    assert_eq!(MOST, 500);
    let mut open = Vec::new();
    for _ in 0..MOST {
        open.push(joined(at).await);
    }
    closed(&mut TcpStream::connect(at).await.unwrap()).await;
    assert!(log().contains("the app has as many open as one may"), "{}", log());
    joined(another).await;
    let kept = open.last_mut().unwrap();
    kept.write_all(b"x").await.unwrap();
    assert_eq!(kept.read_u8().await.unwrap(), b'x', "those it has go on");
    drop(open.remove(0));
    let room = async || {
        let mut next = TcpStream::connect(at).await.unwrap();
        matches!(next.read(&mut [0; 3]).await, Ok(3))
    };
    crate::comes_to::comes_to(DONE_WITHIN, "room for one where one was closed", room, |let_in| *let_in).await;
}

/// `ListedNeverClosed` and `StrangersClosed` (`specs/tla/TableLooks.tla`), for an app's connection to a service.
#[test]
fn a_link_that_a_change_another_caller_is_reading_adds_is_waited_for_and_one_it_takes_away_is_gone() {
    let dir = server(&[("svc_db", "127.0.0.1:5432".parse().unwrap())]);
    let linked = table();
    let mut without = table();
    without["services"]["services"][0]["links"] = json!([]);
    write(&dir, "routes.json", &without);
    let state = state(&dir);
    let door = Door::new(Arc::clone(&state), listed(1, "svc_db", "prj_web"), None);
    assert_eq!(door.leads_to(), Err(NOT_LINKED));
    write(&dir, "routes.json", &linked);
    assert_eq!(once_another_has_read(&state, || door.leads_to()), Ok(LeadsTo::Here(5432)));
    write(&dir, "routes.json", &without);
    assert_eq!(once_another_has_read(&state, || door.leads_to()), Err(NOT_LINKED));
}

#[test]
fn an_app_that_neither_the_table_nor_the_change_being_read_links_is_closed() {
    let dir = server(&[("svc_db", "127.0.0.1:5432".parse().unwrap())]);
    let state = state(&dir);
    let stranger = Door::new(Arc::clone(&state), listed(1, "svc_db", "prj_admin"), None);
    assert_eq!(stranger.leads_to(), Err(NOT_LINKED));
    let mut changed = table();
    changed["forwarders"] = json!(["10.0.0.9"]);
    write(&dir, "routes.json", &changed);
    assert_eq!(once_another_has_read(&state, || stranger.leads_to()), Err(NOT_LINKED));
    let unchanged = while_another_reads(&state, || stranger.leads_to());
    assert_eq!(unchanged, Some(Err(NOT_LINKED)), "with no wait once it is read");
}

/// By HTTP a service's name is nobody's, for a visitor and for the very app that is linked to it.
#[tokio::test]
async fn a_services_name_is_an_unknown_one_to_whoever_asks_the_router_for_it() {
    let db = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = server(&[("svc_db", db.local_addr().unwrap())]);
    let state = state(&dir);
    let asked = async |host: &str, caller: Option<&str>| -> (StatusCode, String) {
        let mut request = Request::builder().uri("/").header("host", host).body(Body::empty()).unwrap();
        if let Some(revision) = caller {
            request.extensions_mut().insert(Caller { revision: revision.to_owned(), from: None });
        }
        let answer = crate::router(Arc::clone(&state)).oneshot(request).await.unwrap();
        let status = answer.status();
        let body = answer.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            String::from_utf8_lossy(&body).replace(
                host.to_lowercase().trim_end_matches(|c: char| c == ':' || c.is_ascii_digit()),
                "<name>",
            ),
        )
    };
    for caller in [None, Some("rev_web_1")] {
        let unknown = asked("no-such.services.internal", caller).await;
        assert_eq!(unknown.0, StatusCode::NOT_FOUND, "{unknown:?}");
        for host in
            ["shop-db.services.internal", "shop-db.services.internal:5432", "SHOP-DB.services.internal:80"]
        {
            assert_eq!(asked(host, caller).await, unknown, "{host}, asked by {caller:?}");
        }
    }
    nothing_reaches(&db, "nothing of it reached the service").await;
}
