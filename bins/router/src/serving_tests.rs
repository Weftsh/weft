use tokio::io::{AsyncReadExt, AsyncWriteExt};
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::waits::Waits;

/// How long a visitor has for a request's head, where a test is not about it.
const HEAD: Duration = Waits::REAL.head;

async fn answering(_request: hyper::Request<Incoming>) -> Result<axum::response::Response, Infallible> {
    Ok(axum::response::Response::new(Body::from("answered")))
}

#[tokio::test]
async fn answers_a_visitor_whose_request_arrives_after_the_router_is_asked_to_stop() {
    // The connection was taken a moment before the router was asked to stop; its request is still on its way.
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (stopper, stop) = Stop::new();
    stopper.stop();
    let serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop, HEAD));
    tokio::task::yield_now().await;
    visitor.write_all(b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n\r\n").await.unwrap();
    let mut answer = String::new();
    visitor.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer:?}");
    assert!(answer.ends_with("answered"), "{answer:?}");
    // Answered, the connection closes: the router is stopping.
    serving.await.unwrap();
}

#[tokio::test]
async fn closes_at_once_a_connection_whose_requests_are_answered_when_the_router_stops() {
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (stopper, stop) = Stop::new();
    let serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop, HEAD));
    visitor.write_all(b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n\r\n").await.unwrap();
    let mut answer = [0_u8; 256];
    let read = visitor.read(&mut answer).await.unwrap();
    assert!(answer[..read].starts_with(b"HTTP/1.1 200"));
    // Kept alive and idle: nothing is on its way, so nothing waits for it.
    let started = std::time::Instant::now();
    stopper.stop();
    serving.await.unwrap();
    // ast-grep-ignore: test-limit-counts-a-halt -- held against the router's own limit, which runs on the real clock.
    let at_once = started.elapsed() < FIRST_REQUEST_WITHIN;
    assert!(at_once, "{:?}", started.elapsed());
}

#[tokio::test]
async fn closes_a_connection_that_never_asks_once_its_moment_has_passed() {
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (stopper, stop) = Stop::new();
    let started = std::time::Instant::now();
    stopper.stop();
    connection(server, hyper::service::service_fn(answering), stop, HEAD).await;
    // ast-grep-ignore: test-limit-counts-a-halt -- held against the router's own limit, which runs on the real clock.
    let given = started.elapsed() >= FIRST_REQUEST_WITHIN;
    assert!(given, "{:?}", started.elapsed());
    // ast-grep-ignore: test-limit-counts-a-halt -- held against the router's own limit, which runs on the real clock.
    let in_time = started.elapsed() < DRAIN;
    assert!(in_time, "{:?}", started.elapsed());
    let mut rest = Vec::new();
    assert_eq!(visitor.read_to_end(&mut rest).await.unwrap(), 0, "closed with nothing said");
}

/// A proxied answer leaves in two writes, its head and then its body as the app sends it. With Nagle's algorithm on,
/// the body waits for the visitor to acknowledge the head, which a visitor delays by up to 40 ms: the load suite
/// measured 41 ms at the 95th percentile where the app answered in 0.14 ms (decision 0118).
#[tokio::test]
async fn every_connection_the_router_takes_sends_each_write_at_once() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let _visitor = tokio::net::TcpStream::connect(address).await.unwrap();
    let (stream, _) = taken(listener.accept().await).await.unwrap();
    assert!(stream.nodelay().unwrap(), "Nagle's algorithm is off");
}

#[tokio::test]
async fn every_connection_the_router_makes_sends_each_write_at_once() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stream = connect(listener.local_addr().unwrap()).await.unwrap();
    assert!(stream.nodelay().unwrap(), "Nagle's algorithm is off");
}

/// Sends `bytes` one at a time, `apart` between them, for as long as the connection takes them.
async fn drip(visitor: &mut tokio::io::DuplexStream, bytes: &[u8], apart: Duration) {
    for byte in bytes {
        if visitor.write_all(std::slice::from_ref(byte)).await.is_err() {
            return;
        }
        tokio::time::sleep(apart).await;
    }
}

/// A slow client (slowloris) sends its request head a byte at a time and never ends it, to hold the connection open:
/// a few hundred such clients would hold every connection a server can take.
#[tokio::test]
async fn closes_a_connection_whose_request_head_never_ends() {
    let within = Duration::from_millis(300);
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (_stopper, stop) = Stop::new();
    let started = std::time::Instant::now();
    let serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop, within));
    // A head that never ends: header after header, a byte every 50 ms, for far longer than its limit.
    let mut head = b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n".to_vec();
    head.extend(b"X-Slow: 1\r\n".repeat(20));
    tokio::select! {
        () = drip(&mut visitor, &head, Duration::from_millis(50)) => {}
        () = tokio::time::sleep(Duration::from_secs(5)) => {}
    }
    Limit::of(Duration::from_secs(5)).wait_for(serving).await.expect("the connection closed").unwrap();
    // ast-grep-ignore: test-limit-counts-a-halt -- held against the router's own limit, which runs on the real clock.
    let given = started.elapsed() >= within;
    assert!(given, "{:?}", started.elapsed());
    let mut answer = Vec::new();
    let _read = visitor.read_to_end(&mut answer).await;
    assert!(!answer.starts_with(b"HTTP/1.1 200"), "{:?}", String::from_utf8_lossy(&answer));
}

#[tokio::test]
async fn closes_a_connection_idle_between_requests_once_as_long_has_passed() {
    let within = Duration::from_millis(300);
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (_stopper, stop) = Stop::new();
    // The moment it answers, before the router begins to count: read by the visitor, once it has the answer, a busy
    // machine had it too late, and the connection closed 0.01 ms too soon by that clock.
    let answered = std::sync::Arc::new(std::sync::OnceLock::new());
    let at = std::sync::Arc::clone(&answered);
    let service = hyper::service::service_fn(move |request| {
        at.get_or_init(std::time::Instant::now);
        answering(request)
    });
    let serving = tokio::spawn(connection(server, service, stop, within));
    // Asked a while after it connected, so that a limit counted from then would close it too soon.
    tokio::time::sleep(Duration::from_millis(100)).await;
    visitor.write_all(b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n\r\n").await.unwrap();
    let mut answer = [0_u8; 256];
    let read = visitor.read(&mut answer).await.unwrap();
    assert!(answer[..read].starts_with(b"HTTP/1.1 200"));
    // Kept alive, and then nothing more is asked.
    Limit::of(Duration::from_secs(5)).wait_for(serving).await.expect("the connection closed").unwrap();
    let idle = answered.get().unwrap().elapsed();
    assert!(idle >= within, "{idle:?}");
}

#[tokio::test]
async fn answers_a_slow_visitor_whose_head_ends_in_time() {
    let within = Duration::from_secs(1);
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (_stopper, stop) = Stop::new();
    let _serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop, within));
    // About 200 ms for the whole head, well inside its limit.
    drip(&mut visitor, b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n\r\n", Duration::from_millis(5)).await;
    let mut answer = [0_u8; 256];
    let read = visitor.read(&mut answer).await.unwrap();
    assert!(answer[..read].starts_with(b"HTTP/1.1 200"), "{:?}", String::from_utf8_lossy(&answer[..read]));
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
