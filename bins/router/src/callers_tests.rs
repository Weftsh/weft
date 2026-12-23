//! The caller ports (decision 0167), on real sockets: the router listens on each the agent lists, for the revision it
//! names, says so once it does, and lets each go as soon as the agent no longer asks for it as it was.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts};
use weft_testkit::{TempDir, free_ports};

use crate::RouterState;
use crate::calls::tests::{NOW, data};
use crate::stopping::{Stop, Stopper};

fn ask_for(dir: &TempDir, ports: &[(u16, &str)]) {
    let ports =
        ports.iter().map(|(port, revision)| CallerPort { port: *port, revision: (*revision).to_owned() });
    let asked = CallerPorts { ports: ports.collect() };
    let temp = dir.path().join("callers.tmp");
    std::fs::write(&temp, serde_json::to_vec(&asked).unwrap()).unwrap();
    std::fs::rename(temp, dir.path().join(CALLERS_FILE)).unwrap();
}

/// Waits, a second at most, for the router to say it listens on exactly `ports`, which it lists by port: what it said
/// last, when it did not.
async fn says(dir: &TempDir, ports: &[(u16, &str)]) -> Result<(), Option<CallerPorts>> {
    let mut wanted: Vec<(u16, String)> =
        ports.iter().map(|(port, revision)| (*port, (*revision).to_owned())).collect();
    wanted.sort();
    let mut said = None;
    for _ in 0..100 {
        let read = std::fs::read(dir.path().join(CALLERS_HELD_FILE)).ok();
        said = read.and_then(|bytes| serde_json::from_slice::<CallerPorts>(&bytes).ok());
        let now: Option<Vec<(u16, String)>> =
            said.as_ref().map(|said| said.ports.iter().map(|p| (p.port, p.revision.clone())).collect());
        if now.as_ref() == Some(&wanted) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(said)
}

/// Waits, five seconds at most, for the router to say it listens on exactly `ports`.
async fn held(dir: &TempDir, ports: &[(u16, &str)]) {
    let mut said = None;
    for _ in 0..5 {
        match says(dir, ports).await {
            Ok(()) => return,
            Err(last) => said = last,
        }
    }
    panic!("the router never said it listens on {ports:?}; it said {said:?}");
}

/// Has a router listen for `revisions`, each on a port of those `picked`: the ports, and what stops it. They were let
/// go of for the router to take, so where another program took one first, it is asked for others.
async fn listening_for<const N: usize>(
    dir: &TempDir,
    revisions: [&str; N],
    picked: impl IntoIterator<Item = [u16; N]>,
) -> ([u16; N], Stopper) {
    let mut keeps = None;
    for ports in picked.into_iter().take(5) {
        let asked: Vec<_> = ports.into_iter().zip(revisions).collect();
        ask_for(dir, &asked);
        if keeps.is_none() {
            keeps = Some(keeping(dir).await);
        }
        let Err(said) = says(dir, &asked).await else { return (ports, keeps.unwrap()) };
        let has = |port: &u16| said.iter().flat_map(|said| &said.ports).any(|held| held.port == *port);
        let another_has = |port| !has(port) && std::net::TcpListener::bind(("127.0.0.1", *port)).is_err();
        if !ports.iter().any(another_has) {
            held(dir, &asked).await;
            return (ports, keeps.unwrap());
        }
    }
    panic!("every port the router was asked to listen on was taken, or it never said it listens there");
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
    let picked = std::iter::repeat_with(free_ports);
    let ([web, admin], _stopper) = listening_for(&dir, ["rev_web_1", "rev_admin_1"], picked).await;
    let told = call(web, "api.internal").await.unwrap();
    assert!(told.starts_with("HTTP/1.1 200") && told.contains("api.weft.test ey"), "{told}");
    let refused = call(admin, "api.internal").await.unwrap();
    assert_eq!(refused, "HTTP/1.1 403 Forbidden | admin shares no network with api.");
}

/// As when another test takes a port between its pick and the router's bind.
#[tokio::test]
async fn asks_for_other_ports_where_another_program_took_one_first() {
    let dir = data(false).await;
    let another = weft_testkit::listener();
    let taken = another.local_addr().unwrap().port();
    let [free] = free_ports();
    let picked = std::iter::once([free, taken]).chain(std::iter::repeat_with(free_ports));
    let ([web, admin], _stopper) = listening_for(&dir, ["rev_web_1", "rev_admin_1"], picked).await;
    assert!(web != taken && admin != taken, "{web} and {admin}");
    assert!(call(web, "api.internal").await.unwrap().starts_with("HTTP/1.1 200"));
}

#[tokio::test]
async fn lets_a_port_go_when_the_agent_no_longer_lists_it_or_lists_it_for_another_revision() {
    let dir = data(false).await;
    let picked = std::iter::repeat_with(free_ports);
    let ([web, other], _stopper) = listening_for(&dir, ["rev_web_1", "rev_web_2"], picked).await;
    ask_for(&dir, &[(other, "rev_admin_1")]);
    held(&dir, &[(other, "rev_admin_1")]).await;
    assert!(call(web, "api.internal").await.is_err(), "nothing listens on a port the agent let go");
    let refused = call(other, "api.internal").await.unwrap();
    assert!(refused.starts_with("HTTP/1.1 403"), "the port now calls as admin's app: {refused}");
}

#[tokio::test]
async fn binds_a_port_another_process_holds_once_it_lets_go_and_lets_every_port_go_when_it_stops() {
    let dir = data(false).await;
    let before = weft_testkit::listener();
    let port = before.local_addr().unwrap().port();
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
