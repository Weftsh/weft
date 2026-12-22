//! The caller ports (decision 0167), on real sockets: the router listens on each the agent lists, for the revision it
//! names, says so once it does, and lets each go as soon as the agent no longer asks for it as it was.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts};
use weft_testkit::{TempDir, free_port, free_ports};

use crate::RouterState;
use crate::calls::tests::{NOW, data};
use crate::stopping::{Stop, Stopper};
use crate::watched::Watched;

fn ask_for(dir: &TempDir, ports: &[(u16, &str)]) {
    let ports =
        ports.iter().map(|(port, revision)| CallerPort { port: *port, revision: (*revision).to_owned() });
    let asked = CallerPorts { ports: ports.collect() };
    let temp = dir.path().join("callers.tmp");
    std::fs::write(&temp, serde_json::to_vec(&asked).unwrap()).unwrap();
    std::fs::rename(temp, dir.path().join(CALLERS_FILE)).unwrap();
}

/// Waits, five seconds at most, for the router to say it listens on exactly `ports`, which it lists by port.
async fn held(dir: &TempDir, ports: &[(u16, &str)]) {
    let mut wanted: Vec<(u16, String)> =
        ports.iter().map(|(port, revision)| (*port, (*revision).to_owned())).collect();
    wanted.sort();
    let mut said = None;
    for _ in 0..500 {
        let read = std::fs::read(dir.path().join(CALLERS_HELD_FILE)).ok();
        said = read.and_then(|bytes| serde_json::from_slice::<CallerPorts>(&bytes).ok());
        let now: Option<Vec<(u16, String)>> =
            said.as_ref().map(|said| said.ports.iter().map(|p| (p.port, p.revision.clone())).collect());
        if now.as_ref() == Some(&wanted) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the router never said it listens on {wanted:?}; it said {said:?}");
}

/// What a call on `port` to `host` answered, its status line and body, or why it could not be made.
async fn call(port: u16, host: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await?;
    let status = answer.lines().next().unwrap_or_default().to_owned();
    let body = answer.split_once("\r\n\r\n").map_or("", |(_, body)| body).trim();
    Ok(format!("{status} | {body}"))
}

async fn keeping(dir: &TempDir) -> Stopper {
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let (stopper, stop) = Stop::new();
    tokio::spawn(super::keep(state, stop));
    stopper
}

#[tokio::test]
async fn listens_on_each_port_the_agent_lists_and_takes_its_calls_as_that_apps() {
    let dir = data(false).await;
    let [web, admin] = free_ports();
    ask_for(&dir, &[(web, "rev_web_1"), (admin, "rev_admin_1")]);
    let _stopper = keeping(&dir).await;
    held(&dir, &[(web, "rev_web_1"), (admin, "rev_admin_1")]).await;
    let told = call(web, "api.internal").await.unwrap();
    assert!(told.starts_with("HTTP/1.1 200") && told.contains("api.weft.test ey"), "{told}");
    let refused = call(admin, "api.internal").await.unwrap();
    assert_eq!(refused, "HTTP/1.1 403 Forbidden | admin shares no network with api.");
}

#[tokio::test]
async fn lets_a_port_go_when_the_agent_no_longer_lists_it_or_lists_it_for_another_revision() {
    let dir = data(false).await;
    let [web, other] = free_ports();
    ask_for(&dir, &[(web, "rev_web_1"), (other, "rev_web_2")]);
    let _stopper = keeping(&dir).await;
    held(&dir, &[(web, "rev_web_1"), (other, "rev_web_2")]).await;
    ask_for(&dir, &[(other, "rev_admin_1")]);
    held(&dir, &[(other, "rev_admin_1")]).await;
    assert!(call(web, "api.internal").await.is_err(), "nothing listens on a port the agent let go");
    let refused = call(other, "api.internal").await.unwrap();
    assert!(refused.starts_with("HTTP/1.1 403"), "the port now calls as admin's app: {refused}");
}

#[tokio::test]
async fn binds_a_port_another_process_holds_once_it_lets_go_and_lets_every_port_go_when_it_stops() {
    let dir = data(false).await;
    let port = free_port();
    let before = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    ask_for(&dir, &[(port, "rev_web_1")]);
    let stopper = keeping(&dir).await;
    held(&dir, &[]).await;
    drop(before);
    held(&dir, &[(port, "rev_web_1")]).await;
    assert!(call(port, "api.internal").await.unwrap().starts_with("HTTP/1.1 200"));
    stopper.stop();
    for _ in 0..500 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the router still holds port {port} after it stopped");
}

#[tokio::test]
async fn takes_a_port_up_again_whose_listener_ended_though_the_agent_asks_for_nothing_new() {
    let dir = data(false).await;
    let [web, other] = free_ports();
    ask_for(&dir, &[(web, "rev_web_1"), (other, "rev_web_2")]);
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)));
    let ((_stopper, stop), wanted) = (Stop::new(), Watched::<CallerPorts>::default());
    let (wanted, mut held) = (wanted.current(&dir.path().join(CALLERS_FILE)), super::Held::new());
    super::apply(&state, &wanted, &mut held, &mut BTreeSet::new(), &stop).await;
    assert!(call(web, "api.internal").await.unwrap().starts_with("HTTP/1.1 200"));
    let untouched = held.get(&other).unwrap().1.id();

    // Ended as a panic ends it: its listener gone, and nobody told.
    held.get(&web).unwrap().1.abort();
    while !held.get(&web).unwrap().1.is_finished() {
        tokio::task::yield_now().await;
    }
    assert!(call(web, "api.internal").await.is_err());

    super::apply(&state, &wanted, &mut held, &mut BTreeSet::new(), &stop).await;
    assert!(call(web, "api.internal").await.unwrap().starts_with("HTTP/1.1 200"));
    assert_eq!(held.get(&other).unwrap().1.id(), untouched, "a port still listened on is left as it is");
}
