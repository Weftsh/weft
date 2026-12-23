//! A burst of requests to an app reached through a forwarder that takes each connection at once and only then opens its
//! own to the app, as pasta does (decision 0166). The app keeps five connections it has not taken yet, as Python's
//! `http.server` does: while it answers within the settling time none is dropped, however fast the machine is, and one
//! that takes none for longer still answers every request. Connections are counted, never timed.

use std::io::{BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream as StdStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::Instant;

use super::{Openings, Paced};
use crate::proxy::AppClient;

/// What decision 0166 promises, written out here and never taken from the router's own constants: a test that compares
/// the router with its own limit passes at any limit.
const AT_ONCE: usize = 4;
const SETTLING: Duration = Duration::from_millis(20);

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

/// The connections on their way to the app: how many the forwarder has begun, how many of them the app has not taken
/// yet, and the most that was at any moment. The app's kernel queues six of those at once, and drops the rest.
#[derive(Default)]
struct Untaken {
    begun: AtomicUsize,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Untaken {
    fn begin(&self) {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        self.begun.fetch_add(1, Ordering::SeqCst);
    }

    fn take(&self) {
        self.now.fetch_sub(1, Ordering::SeqCst);
    }
}

/// An app on the loopback with a queue of five, answering each connection on a thread of its own. It takes its first
/// once `after` connections to it have begun, however long that is, and then one every half millisecond, as a Python
/// server's loop does.
fn app(untaken: &Arc<Untaken>, after: usize) -> u16 {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let listener = socket.listen(5).unwrap().into_std().unwrap();
    listener.set_nonblocking(false).unwrap();
    let port = listener.local_addr().unwrap().port();
    let untaken = Arc::clone(untaken);
    std::thread::spawn(move || {
        while untaken.begun.load(Ordering::SeqCst) < after {
            std::thread::sleep(Duration::from_micros(500));
        }
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            untaken.take();
            std::thread::spawn(move || answer(stream));
            std::thread::sleep(Duration::from_micros(500));
        }
    });
    port
}

/// Takes every connection at once and joins each to one of its own to the app, as pasta does.
async fn forwarder(app: u16, untaken: &Arc<Untaken>) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let untaken = Arc::clone(untaken);
    tokio::spawn(async move {
        loop {
            let Ok((mut visitor, _)) = listener.accept().await else { return };
            untaken.begin();
            tokio::spawn(async move {
                let Ok(mut to_app) = TcpStream::connect((Ipv4Addr::LOCALHOST, app)).await else { return };
                drop(tokio::io::copy_bidirectional(&mut visitor, &mut to_app).await);
            });
        }
    });
    port
}

/// Sends fifty requests at once through a forwarder to an app that takes its first connection once `after` have
/// begun, and sees each answered. Says how many connections the app had not taken, at the most.
async fn fifty_at_once(client: AppClient, after: usize) -> usize {
    let untaken = Arc::new(Untaken::default());
    let forwarder = forwarder(app(&untaken, after), &untaken).await;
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
    untaken.most.load(Ordering::SeqCst)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fifty_requests_at_once_through_a_forwarder_never_overflow_the_queue_of_an_app_that_answers_in_time()
{
    // The app answers in time however slow this machine is: a connection settles by its answer alone.
    let openings = Arc::new(Openings::settling_in(Duration::from_secs(3600)));
    let paced = Paced { http: HttpConnector::new(), openings };
    let most = fifty_at_once(Client::builder(TokioExecutor::new()).build(paced), AT_ONCE).await;
    assert_eq!(most, AT_ONCE, "the most connections the app had not taken at once: its queue holds five");
}

/// What the router cannot keep (decision 0166): the app takes nothing until a second four have begun, which they only
/// do once [`SETTLING`] has passed without an answer, so its queue overflows. The kernel tries again what it dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_that_takes_no_connection_for_longer_than_settling_is_sent_more_and_answers_every_request() {
    let most = fifty_at_once(crate::proxy::client(), 2 * AT_ONCE).await;
    assert!(most >= 2 * AT_ONCE, "at most {most} connections were untaken at once");
}

#[tokio::test(start_paused = true)]
async fn a_connection_past_the_first_four_waits_for_an_answer_or_for_settling() {
    // As the router's own client is made.
    let openings = Paced::new(HttpConnector::new()).openings;
    let started = Instant::now();
    let mut new = Vec::new();
    for _ in 0..AT_ONCE {
        new.push(openings.open("app").await);
    }
    assert_eq!(started.elapsed(), Duration::ZERO);

    // Another app's connections are counted apart.
    drop(openings.open("another").await);
    assert_eq!(started.elapsed(), Duration::ZERO);

    // An answer on one lets one more open at once.
    drop(new.pop());
    new.push(openings.open("app").await);
    assert_eq!(started.elapsed(), Duration::ZERO);

    // Without one, the next opens when the first four have settled, and three more with it.
    for _ in 0..AT_ONCE {
        new.push(openings.open("app").await);
        assert_eq!(started.elapsed(), SETTLING);
    }
    new.push(openings.open("app").await);
    assert_eq!(started.elapsed(), 2 * SETTLING);
}
