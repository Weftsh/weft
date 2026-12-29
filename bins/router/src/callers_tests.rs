//! The caller ports (decision 0167), on real sockets: the router listens on each the agent lists, for the revision it
//! names, says so once it does, and lets each go as soon as the agent no longer asks for it as it was.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::Instant;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts};
use weft_testkit::{TempDir, free_ports};

use crate::RouterState;
use crate::calls::tests::{NOW, data};
use crate::comes_to::{DONE_WITHIN, comes_to};
use crate::stopping::{Stop, Stopper};

fn ask_for(dir: &TempDir, ports: &[(u16, &str)]) {
    let ports =
        ports.iter().map(|(port, revision)| CallerPort { port: *port, revision: (*revision).to_owned() });
    let asked = CallerPorts { ports: ports.collect(), services: Vec::new() };
    let temp = dir.path().join("callers.tmp");
    std::fs::write(&temp, serde_json::to_vec(&asked).unwrap()).unwrap();
    std::fs::rename(temp, dir.path().join(CALLERS_FILE)).unwrap();
}

/// How long something must listen on a port the router says nothing of before it is another program: the router looks
/// eight times meanwhile, and says what it listens on right after it has bound it.
const ANOTHERS_AFTER: Duration = Duration::from_secs(2);

/// Waits for the router to say it listens on exactly `ports`, each let go of for it to take. Where something listens on
/// one and the router does not say it does, likely another program, this gives what it saw, without waiting out the
/// limit.
async fn held_unless_taken(dir: &TempDir, ports: &[(u16, &str)]) -> Result<(), String> {
    let mut wanted: Vec<(u16, String)> =
        ports.iter().map(|(port, revision)| (*port, (*revision).to_owned())).collect();
    wanted.sort();
    let (started, mut refused_since) = (Instant::now(), None);
    loop {
        // Judged before the look, so that one is taken after the limit however long this thread was held up.
        let last = started.elapsed() >= DONE_WITHIN;
        let read = std::fs::read(dir.path().join(CALLERS_HELD_FILE)).ok();
        let said = read.and_then(|bytes| serde_json::from_slice::<CallerPorts>(&bytes).ok());
        let now: Option<Vec<(u16, String)>> =
            said.as_ref().map(|said| said.ports.iter().map(|p| (p.port, p.revision.clone())).collect());
        if now.as_ref() == Some(&wanted) {
            return Ok(());
        }
        let has = |port: u16| said.iter().flat_map(|said| &said.ports).any(|held| held.port == port);
        let refused = |port| !has(port) && std::net::TcpListener::bind(("127.0.0.1", port)).is_err();
        let unsaid: Vec<u16> = ports.iter().map(|(port, _)| *port).filter(|port| refused(*port)).collect();
        if unsaid.is_empty() {
            refused_since = None;
        } else if refused_since.get_or_insert_with(Instant::now).elapsed() >= ANOTHERS_AFTER {
            return Err(format!(
                "something listens on {unsaid:?} of {ports:?}, and the router said {said:?}"
            ));
        }
        assert!(!last, "the router never said it listens on {ports:?}, in {DONE_WITHIN:?}; it said {said:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Has a router listen for `revisions`, each on a port of those `picked`: the ports, and what stops it. They were let
/// go of for the router to take, so where another program took one first, it is asked for others.
async fn listening_for<const N: usize>(
    dir: &TempDir,
    revisions: [&str; N],
    picked: impl IntoIterator<Item = [u16; N]>,
) -> ([u16; N], Stopper) {
    let (mut keeps, mut saw) = (None, Vec::new());
    for ports in picked.into_iter().take(5) {
        let asked: Vec<_> = ports.into_iter().zip(revisions).collect();
        ask_for(dir, &asked);
        if keeps.is_none() {
            keeps = Some(keeping(dir).await);
        }
        match held_unless_taken(dir, &asked).await {
            Ok(()) => return (ports, keeps.unwrap()),
            Err(why) => saw.push(why),
        }
    }
    panic!("each time a port was taken, or the router never said it listens there: {saw:#?}");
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
    let mut saw = Vec::new();
    for _ in 0..5 {
        match lets_ports_go().await {
            Ok(()) => return,
            Err(why) => saw.push(why),
        }
    }
    panic!("each time something listens on a port the agent let go, or was not said to listen: {saw:#?}");
}

/// The test above on two ports. Gives what it saw where something still listens on one the router should have let go:
/// another test may have taken it, so all of it is done again on others. A router that keeps its ports does so on each.
async fn lets_ports_go() -> Result<(), String> {
    let dir = data(false).await;
    let picked = std::iter::repeat_with(free_ports);
    let ([web, other], _stopper) = listening_for(&dir, ["rev_web_1", "rev_web_2"], picked).await;
    ask_for(&dir, &[(other, "rev_admin_1")]);
    held_unless_taken(&dir, &[(other, "rev_admin_1")]).await?;
    if TcpStream::connect(("127.0.0.1", web)).await.is_ok() {
        return Err(format!("something still listens on {web}, which the agent no longer lists"));
    }
    let refused = call(other, "api.internal").await.unwrap();
    assert!(refused.starts_with("HTTP/1.1 403"), "the port now calls as admin's app: {refused}");
    Ok(())
}

#[tokio::test]
async fn binds_a_port_another_process_holds_once_it_lets_go_and_lets_every_port_go_when_it_stops() {
    let mut saw = Vec::new();
    for _ in 0..5 {
        match binds_a_port_let_go_and_lets_it_go().await {
            Ok(()) => return,
            Err(why) => saw.push(why),
        }
    }
    panic!(
        "each time the port was taken before the router bound it, or it never said it listens there: {saw:#?}"
    );
}

/// The test above on one port. Gives what it saw where another test took it before the router bound it: then all of it
/// is done again on another. One that takes it after the router stopped is waited for, as no test holds one for long.
async fn binds_a_port_let_go_and_lets_it_go() -> Result<(), String> {
    let dir = data(false).await;
    let before = weft_testkit::listener();
    let port = before.local_addr().unwrap().port();
    ask_for(&dir, &[(port, "rev_web_1")]);
    let stopper = keeping(&dir).await;
    held_unless_taken(&dir, &[]).await.expect("it listens on none while another process has the port");
    drop(before);
    held_unless_taken(&dir, &[(port, "rev_web_1")]).await?;
    assert!(call(port, "api.internal").await.unwrap().starts_with("HTTP/1.1 200"));
    stopper.stop();
    let refused = async || std::net::TcpListener::bind(("127.0.0.1", port)).err();
    comes_to(
        DONE_WITHIN,
        "what a bind of the stopped router's port is refused with",
        refused,
        Option::is_none,
    )
    .await;
    Ok(())
}
