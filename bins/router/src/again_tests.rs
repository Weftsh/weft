//! An app whose kept connections close as the next request reaches them, as Node's do once idle for five seconds: the
//! router sends a request with no body again on a new connection, and this server's own delivery of a job with its
//! payload, and nothing else.

use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::extract::Request;
use http_body_util::BodyExt;

use super::send;
use crate::proxy::client;

/// An app on the loopback that answers the first `answers` requests on each connection, saying which connection it
/// is, then reads the next one and closes the connection without answering it. Says its address and how many requests
/// it has read.
fn app(answers: usize) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let read = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&read);
    std::thread::spawn(move || {
        for (connection, stream) in listener.incoming().enumerate() {
            let Ok(stream) = stream else { return };
            let read = Arc::clone(&counted);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut writer = stream;
                for answered in 0.. {
                    let Some(body) = request(&mut reader) else { return };
                    read.fetch_add(1, Ordering::SeqCst);
                    if answered == answers {
                        return;
                    }
                    let said = format!("connection {connection} read {body} bytes");
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", said.len());
                    if writer.write_all(format!("{head}{said}").as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (address, read)
}

/// Reads one request from `reader`, saying how many bytes its body held, or nothing once the connection has ended.
fn request(reader: &mut BufReader<std::net::TcpStream>) -> Option<usize> {
    let (mut line, mut length) = (String::new(), 0);
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(length)
}

fn to(address: &str, method: &str, body: &'static str) -> Request {
    let request =
        Request::builder().method(method).uri(format!("http://{address}/")).header("host", "shop.weft.test");
    request.body(if body.is_empty() { Body::empty() } else { Body::from(body) }).unwrap()
}

/// A POST of `payload` naming job `bgj_1`, as the agent delivers one, and as the firewall marks it when it carried
/// this server's own key (`ours`).
fn delivery(address: &str, payload: &'static str, ours: bool) -> Request {
    let mut request = to(address, "POST", payload);
    request.headers_mut().insert("x-weft-job-id", "bgj_1".parse().unwrap());
    request.headers_mut().insert("content-length", payload.len().to_string().parse().unwrap());
    if ours {
        request.extensions_mut().insert(crate::firewall::ThisServer);
    }
    request
}

/// Sends `request` and says what came back, or why nothing did.
async fn answer(client: &crate::proxy::AppClient, request: Request) -> Result<String, String> {
    let answered = send(client, request).await.map_err(|error| format!("{error:?}"))?;
    let body = answered.into_body().collect().await.map_err(|error| error.to_string())?.to_bytes();
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Lets the connection that answered go back to the pool, as it does once its answer has been read.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn sends_a_get_again_on_a_new_connection_when_the_app_closed_a_kept_one_under_it() {
    let (address, read) = app(1);
    let client = client();
    assert_eq!(answer(&client, to(&address, "GET", "")).await.as_deref(), Ok("connection 0 read 0 bytes"));
    settle().await;
    let again = answer(&client, to(&address, "GET", "")).await;
    assert_eq!(
        read.load(Ordering::SeqCst),
        3,
        "the second GET went to the kept connection, then to a new one"
    );
    assert_eq!(again.as_deref(), Ok("connection 1 read 0 bytes"));
}

#[tokio::test]
async fn never_sends_a_post_again_whose_kept_connection_closed_under_it() {
    let (address, read) = app(1);
    let client = client();
    assert_eq!(answer(&client, to(&address, "GET", "")).await.as_deref(), Ok("connection 0 read 0 bytes"));
    settle().await;
    let posted = answer(&client, to(&address, "POST", "order=1")).await;
    assert!(posted.is_err(), "{posted:?}");
    assert_eq!(read.load(Ordering::SeqCst), 2, "the app read the POST once, and was never sent it again");
}

#[tokio::test]
async fn sends_this_servers_own_job_delivery_again_with_its_payload_when_the_app_closed_a_kept_connection() {
    let (address, read) = app(1);
    let client = client();
    assert_eq!(answer(&client, to(&address, "GET", "")).await.as_deref(), Ok("connection 0 read 0 bytes"));
    settle().await;
    let delivered = answer(&client, delivery(&address, r#"{"to":"ada"}"#, true)).await;
    assert_eq!(read.load(Ordering::SeqCst), 3, "the delivery went to the kept connection, then to a new one");
    assert_eq!(delivered.as_deref(), Ok("connection 1 read 12 bytes"), "deliveries are at least once (0057)");
}

#[tokio::test]
async fn never_sends_again_a_visitors_post_that_names_a_job() {
    let (address, read) = app(1);
    let client = client();
    assert_eq!(answer(&client, to(&address, "GET", "")).await.as_deref(), Ok("connection 0 read 0 bytes"));
    settle().await;
    let posted = answer(&client, delivery(&address, "order=1", false)).await;
    assert!(posted.is_err(), "{posted:?}");
    assert_eq!(read.load(Ordering::SeqCst), 2, "a visitor's POST is sent once, whatever headers it writes");
}

#[tokio::test]
async fn never_sends_again_a_get_the_app_dropped_on_a_connection_opened_for_it() {
    let (address, read) = app(0);
    let client = client();
    let dropped = answer(&client, to(&address, "GET", "")).await;
    assert!(dropped.is_err(), "{dropped:?}");
    assert_eq!(
        read.load(Ordering::SeqCst),
        1,
        "a request the app drops on a new connection is its own doing"
    );
}
