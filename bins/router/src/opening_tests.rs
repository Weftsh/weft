//! A burst of requests to an app reached through a forwarder that takes each connection at once and only then opens its
//! own to the app, as pasta does (decision 0166): the app, which keeps five connections it has not taken yet, as
//! Python's `http.server` does, never has one dropped, so no request waits on the kernel trying again.

use std::io::{BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream as StdStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::Instant;

/// The kernel first tries a dropped connection again a second after it was refused.
const TRIED_AGAIN: Duration = Duration::from_millis(900);

/// Answers each request on a connection, for as long as it is kept open.
fn answer(stream: StdStream) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(stream) => stream,
        Err(_) => return,
    });
    let mut writer = stream;
    let mut line = String::new();
    loop {
        let mut ended = false;
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) if line == "\r\n" => break,
                Ok(_) => ended = true,
            }
        }
        if !ended || writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").is_err() {
            return;
        }
    }
}

/// An app on the loopback with a queue of five, taking a new connection only every half millisecond, as a Python
/// server's loop does, and answering each on a thread of its own.
fn app() -> u16 {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let listener = socket.listen(5).unwrap().into_std().unwrap();
    listener.set_nonblocking(false).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            std::thread::spawn(move || answer(stream));
            std::thread::sleep(Duration::from_micros(500));
        }
    });
    port
}

/// Takes every connection at once and joins each to one of its own to the app, as pasta does; says how long the
/// slowest of its own took to be taken.
async fn forwarder(app: u16) -> (u16, Arc<Mutex<Duration>>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let slowest = Arc::new(Mutex::new(Duration::ZERO));
    let kept = Arc::clone(&slowest);
    tokio::spawn(async move {
        loop {
            let Ok((mut visitor, _)) = listener.accept().await else { return };
            let slowest = Arc::clone(&kept);
            tokio::spawn(async move {
                let started = Instant::now();
                let Ok(mut to_app) = TcpStream::connect((Ipv4Addr::LOCALHOST, app)).await else { return };
                let took = started.elapsed();
                {
                    let mut slowest = slowest.lock().unwrap();
                    *slowest = (*slowest).max(took);
                }
                drop(tokio::io::copy_bidirectional(&mut visitor, &mut to_app).await);
            });
        }
    });
    (port, slowest)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_requests_at_once_through_a_forwarder_never_overflow_the_apps_queue() {
    let (forwarder, slowest) = forwarder(app()).await;
    let client = crate::proxy::client();
    let started = Instant::now();
    let requests: Vec<_> = (0..50)
        .map(|_| {
            let client = client.clone();
            let request = Request::get(format!("http://127.0.0.1:{forwarder}/")).body(Body::empty()).unwrap();
            tokio::spawn(async move { client.request(request).await.map(|answer| answer.status()) })
        })
        .collect();
    for request in requests {
        assert_eq!(request.await.unwrap().unwrap(), StatusCode::OK);
    }
    let took = started.elapsed();
    let slowest = *slowest.lock().unwrap();
    assert!(
        slowest < TRIED_AGAIN,
        "a connection to the app waited {slowest:?} to be taken: its queue was full, and the kernel tried again"
    );
    assert!(took < TRIED_AGAIN, "fifty requests took {took:?}");
}
