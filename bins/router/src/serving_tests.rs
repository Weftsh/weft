use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

async fn answering(_request: hyper::Request<Incoming>) -> Result<axum::response::Response, Infallible> {
    Ok(axum::response::Response::new(Body::from("answered")))
}

#[tokio::test]
async fn answers_a_visitor_whose_request_arrives_after_the_router_is_asked_to_stop() {
    // The connection was taken a moment before the router was asked to stop; its request is still on its way.
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (stopper, stop) = Stop::new();
    stopper.stop();
    let serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop));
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
    let serving = tokio::spawn(connection(server, hyper::service::service_fn(answering), stop));
    visitor.write_all(b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\n\r\n").await.unwrap();
    let mut answer = [0_u8; 256];
    let read = visitor.read(&mut answer).await.unwrap();
    assert!(answer[..read].starts_with(b"HTTP/1.1 200"));
    // Kept alive and idle: nothing is on its way, so nothing waits for it.
    let started = std::time::Instant::now();
    stopper.stop();
    serving.await.unwrap();
    assert!(started.elapsed() < FIRST_REQUEST_WITHIN, "{:?}", started.elapsed());
}

#[tokio::test]
async fn closes_a_connection_that_never_asks_once_its_moment_has_passed() {
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (stopper, stop) = Stop::new();
    let started = std::time::Instant::now();
    stopper.stop();
    connection(server, hyper::service::service_fn(answering), stop).await;
    assert!(started.elapsed() >= FIRST_REQUEST_WITHIN, "{:?}", started.elapsed());
    assert!(started.elapsed() < DRAIN, "{:?}", started.elapsed());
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
