//! Callers that make the control plane wait: each is let go of in time, and nobody else is. On a paused clock, over
//! connections in memory, so half a minute takes none.

use axum::routing::{get, post};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;
use weft_adapter_fakes::MemoryChangeFeed;
use weft_domain::TeamId;
use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};
use weft_testkit::time_that_ran::Limit;

use super::*;

fn app() -> Router {
    let held = || async {
        tokio::time::sleep(Duration::from_secs(300)).await;
        "at last"
    };
    let peer = |ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.to_string() };
    Router::new()
        .route("/", get(|| async { "answered" }))
        .route("/read", post(|body: Bytes| async move { body.len().to_string() }))
        .route("/held", get(held))
        .route("/peer", get(peer))
        .route("/large", get(|| async { vec![0_u8; 1 << 20] }))
}

/// A connection to the control plane, how to stop it, and what serves it, which ends once the connection has closed.
fn connected() -> (DuplexStream, watch::Sender<bool>, tokio::task::JoinHandle<()>) {
    let (caller, server) = tokio::io::duplex(4096);
    let (stop, stopped) = watch::channel(false);
    let peer = SocketAddr::from(([203, 0, 113, 7], 40_000));
    (caller, stop, tokio::spawn(connection(server, peer, app(), stopped)))
}

async fn ask(caller: &mut DuplexStream, request: &str) {
    caller.write_all(request.as_bytes()).await.unwrap();
}

/// What the caller reads next, up to a whole small answer.
async fn answer(caller: &mut DuplexStream) -> String {
    let mut read = vec![0; 4096];
    let length = caller.read(&mut read).await.unwrap();
    String::from_utf8_lossy(&read[..length]).into_owned()
}

/// How long the connection stays open while its caller does nothing more.
async fn open_for(serving: tokio::task::JoinHandle<()>) -> Duration {
    let since = Instant::now();
    Limit::of(Duration::from_secs(3600)).wait_for(serving).await.expect("held for an hour").unwrap();
    since.elapsed()
}

#[tokio::test(start_paused = true)]
async fn closes_a_connection_that_never_asks_anything() {
    let (_caller, _stop, serving) = connected();
    assert_eq!(open_for(serving).await.as_secs(), FIRST_HEAD.as_secs());
}

#[tokio::test(start_paused = true)]
async fn closes_a_connection_whose_first_head_never_ends_however_often_it_grows() {
    let (mut caller, _stop, serving) = connected();
    ask(&mut caller, "GET / HTTP/1.1\r\nHost: weft.test\r\n").await;
    let drip = tokio::spawn(async move {
        while caller.write_all(b"X-More: 1\r\n").await.is_ok() {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    assert_eq!(open_for(serving).await.as_secs(), FIRST_HEAD.as_secs());
    drip.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn keeps_an_idle_connection_longer_than_a_proxy_does_and_then_closes_it() {
    let (mut caller, _stop, serving) = connected();
    ask(&mut caller, "GET / HTTP/1.1\r\nHost: weft.test\r\n\r\n").await;
    assert!(answer(&mut caller).await.ends_with("answered"));
    tokio::time::sleep(Duration::from_secs(120)).await;
    ask(&mut caller, "GET / HTTP/1.1\r\nHost: weft.test\r\n\r\n").await;
    assert!(answer(&mut caller).await.ends_with("answered"), "a proxy's connection is there for two minutes");
    assert_eq!(open_for(serving).await.as_secs(), NEXT_HEAD.as_secs());
}

#[tokio::test(start_paused = true)]
async fn lets_go_of_a_body_that_stops_or_drips() {
    for drips_every in [None, Some(Duration::from_secs(20))] {
        let (mut caller, _stop, serving) = connected();
        ask(&mut caller, "POST /read HTTP/1.1\r\nHost: weft.test\r\nContent-Length: 1000\r\n\r\n").await;
        let (mut reads, mut writes) = tokio::io::split(caller);
        let drip = tokio::spawn(async move {
            while let Some(every) = drips_every {
                tokio::time::sleep(every).await;
                if writes.write_all(b"a").await.is_err() {
                    break;
                }
            }
        });
        let open = open_for(serving).await;
        assert!(open <= PIECE + Duration::from_secs(1), "{drips_every:?}: held for {open:?}");
        let mut answer = String::new();
        reads.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
        drip.await.unwrap();
    }
}

/// 300 KB at 10 KB a second: slower than any browser on a poor line, and longer than any piece may take.
#[tokio::test(start_paused = true)]
async fn takes_the_whole_of_a_slow_body_that_keeps_coming() {
    let (mut caller, _stop, _serving) = connected();
    ask(&mut caller, "POST /read HTTP/1.1\r\nHost: weft.test\r\nContent-Length: 300000\r\n\r\n").await;
    // ast-grep-ignore: test-wait-counted-in-looks -- the body's pieces, on a paused clock: it waits for nothing.
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        caller.write_all(&[b'a'; 10_000]).await.unwrap();
    }
    let read = answer(&mut caller).await;
    assert!(read.ends_with("300000"), "{read}");
}

#[tokio::test(start_paused = true)]
async fn lets_go_of_an_answer_nobody_reads() {
    let (mut caller, _stop, serving) = connected();
    ask(&mut caller, "GET /large HTTP/1.1\r\nHost: weft.test\r\n\r\n").await;
    assert_eq!(open_for(serving).await.as_secs(), UNREAD.as_secs());
    drop(caller);
}

/// A claim is held for as long as the server asked: the control plane is what is waited for, not the caller.
#[tokio::test(start_paused = true)]
async fn holds_an_answer_that_is_long_in_coming_past_every_limit() {
    let (mut caller, _stop, _serving) = connected();
    ask(&mut caller, "GET /held HTTP/1.1\r\nHost: weft.test\r\n\r\n").await;
    let read = answer(&mut caller).await;
    assert!(read.starts_with("HTTP/1.1 200") && read.ends_with("at last"), "{read}");
}

#[tokio::test(start_paused = true)]
async fn answers_what_is_in_flight_when_it_stops_and_then_closes() {
    let (mut caller, stop, serving) = connected();
    ask(&mut caller, "GET /held HTTP/1.1\r\nHost: weft.test\r\n\r\n").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    stop.send_replace(true);
    assert!(answer(&mut caller).await.ends_with("at last"));
    assert_eq!(open_for(serving).await.as_secs(), 0);
    let (_idle, stop, serving) = connected();
    stop.send_replace(true);
    assert_eq!(open_for(serving).await.as_secs(), 0, "one that asks nothing holds nothing up");
}

#[tokio::test]
async fn serves_a_listener_and_says_who_called() {
    // Its port stays the test's once it is let go, so that no other test answers there.
    let (listener, kept) = weft_testkit::kept_listener();
    listener.set_nonblocking(true).unwrap();
    let listener = TcpListener::from_std(listener).unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(serve(listener, app(), async move { drop(stopped.await) }));
    let mut caller = TcpStream::connect(kept.address()).await.unwrap();
    caller.write_all(b"GET /peer HTTP/1.1\r\nHost: weft.test\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut answer = String::new();
    caller.read_to_string(&mut answer).await.unwrap();
    assert!(answer.ends_with(&caller.local_addr().unwrap().to_string()), "{answer}");
    drop(stop);
    serving.await.unwrap();
    assert!(TcpStream::connect(kept.address()).await.is_err(), "stopped, it lets its port go");
}

/// A feed that tells the others only once it is let, or fails then.
struct Slow {
    lets: Arc<Semaphore>,
    fails: bool,
}

impl ChangeFeed for Slow {
    async fn announce(&self, _team: Option<&TeamId>) -> Result<(), ChangeFeedError> {
        self.lets.acquire().await.unwrap().forget();
        if self.fails { Err(ChangeFeedError::Unavailable("made up".into())) } else { Ok(()) }
    }

    async fn listen(&self, heard: Arc<dyn Fn(Heard) + Send + Sync>) -> Result<Listening, ChangeFeedError> {
        ChangeFeed::listen(&MemoryChangeFeed::default(), heard).await
    }
}

/// `Leave` in `specs/tla/HeldClaim.tla`: the program ends as this returns, and what it had not told by then is lost.
#[tokio::test(start_paused = true)]
async fn stopped_it_returns_only_once_the_other_control_planes_were_told_or_could_not_be() {
    for fails in [false, true] {
        let lets = Arc::new(Semaphore::new(0));
        let changes = Changes::shared(Slow { lets: Arc::clone(&lets), fails }).await.unwrap();
        changes.announce_aside(&TeamId::parse("team_shop").unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut serving = std::pin::pin!(serve_until_told(listener, app(), async {}, &changes));
        let early = timeout(Duration::from_secs(60), &mut serving).await;
        assert!(early.is_err(), "it returned with a change untold");
        lets.add_permits(1);
        timeout(Duration::from_secs(60), serving).await.expect("it returns once the feed is let");
    }
}

#[test]
fn raises_how_many_connections_it_may_have_open_to_what_the_server_allows() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    let most = limit.maximum.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    // As systemd starts a service whose unit does not say.
    limit.current = Some(most.min(1_024));
    setrlimit(Resource::Nofile, limit).unwrap();
    raise_open_files();
    assert_eq!(getrlimit(Resource::Nofile).current, Some(most));
}
