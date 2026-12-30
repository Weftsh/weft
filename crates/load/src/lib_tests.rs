use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// A server that answers every request with `body` after `delay`, keeping each connection open, and says how many
/// connections it took and which Host headers it saw.
async fn server(body: &'static str, delay: Duration) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (connections, hosts) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(Vec::new())));
    let (counted, seen) = (connections.clone(), hosts.clone());
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            counted.fetch_add(1, Ordering::SeqCst);
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 4096];
                while let Ok(n) = stream.read(&mut buffer).await {
                    if n == 0 {
                        return;
                    }
                    let request = String::from_utf8_lossy(&buffer[..n]).to_lowercase();
                    if let Some(host) = request.lines().find_map(|l| l.strip_prefix("host: ")) {
                        seen.lock().unwrap().push(host.trim().to_owned());
                    }
                    tokio::time::sleep(delay).await;
                    let answer = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}", body.len());
                    if stream.write_all(answer.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    (address, connections, hosts)
}

fn ask(address: &str, expect: Option<&str>) -> Ask {
    Ask {
        url: format!("http://{address}/").parse().unwrap(),
        host: Some("shop.weft.test".to_owned()),
        expect: expect.map(str::to_owned),
        limit: Duration::from_secs(5),
    }
}

#[tokio::test]
async fn latency_keeps_its_connections_and_times_every_request_but_the_warmup() {
    let (address, connections, hosts) = server("shop", Duration::ZERO).await;
    let answers = latency(&ask(&address, Some("shop")), 40, 4, 5).await;
    assert_eq!(answers.len(), 40);
    assert!(answers.iter().all(|a| a.status == 200 && a.expected));
    assert!(connections.load(Ordering::SeqCst) <= 4, "{} connections", connections.load(Ordering::SeqCst));
    let hosts = hosts.lock().unwrap();
    assert_eq!(hosts.len(), 45);
    assert!(hosts.iter().all(|h| h == "shop.weft.test"));
}

#[tokio::test]
async fn a_storm_starts_every_request_at_once_each_on_its_own_connection() {
    let (address, connections, _) = server("shop", Duration::from_millis(200)).await;
    let started = std::time::Instant::now();
    let answers = storm(&ask(&address, None), 20).await;
    assert_eq!(answers.len(), 20);
    assert!(answers.iter().all(|a| a.status == 200 && a.took >= Duration::from_millis(200)));
    assert_eq!(connections.load(Ordering::SeqCst), 20);
    // ast-grep-ignore: test-limit-counts-a-halt -- one after another they take 4 s by the clock.
    let at_once = started.elapsed() < Duration::from_secs(2);
    assert!(at_once, "took {:?}", started.elapsed());
}

#[tokio::test]
async fn an_answer_without_the_expected_text_or_none_at_all_is_counted_as_such() {
    let (address, _, _) = server("another app", Duration::ZERO).await;
    let answers = latency(&ask(&address, Some("shop")), 3, 1, 0).await;
    assert!(answers.iter().all(|a| a.status == 200 && !a.expected));
    // Bound and not listening, so it refuses, and no other test can listen there while it is held.
    let nobody = tokio::net::TcpSocket::new_v4().unwrap();
    nobody.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let answers = storm(&ask(&nobody.local_addr().unwrap().to_string(), None), 2).await;
    assert!(answers.iter().all(|a| a.status == 0));
}

#[tokio::test]
async fn a_request_past_its_limit_counts_as_unanswered() {
    let (address, _, _) = server("shop", Duration::from_secs(60)).await;
    let mut slow = ask(&address, None);
    slow.limit = Duration::from_millis(100);
    let answers = storm(&slow, 1).await;
    assert_eq!(answers[0].status, 0);
    assert!(answers[0].took < Duration::from_secs(30), "it waited for the answer: {:?}", answers[0].took);
}
