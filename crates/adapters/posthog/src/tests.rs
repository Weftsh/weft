use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc;

use super::*;

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// A PostHog on this machine that answers 200 and hands over every body it was sent.
fn posthog_here() -> (String, mpsc::Receiver<(String, Value)>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = line.split_whitespace().nth(1).unwrap().to_owned();
            sent.send((path, serde_json::from_slice(&body).unwrap())).unwrap();
            let _ =
                (&stream).write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    (host, received)
}

async fn here() -> (PostHog, mpsc::Receiver<(String, Value)>) {
    let (host, received) = posthog_here();
    (PostHog::new(&host, "phc_test"), received)
}

#[test]
fn sends_a_batch_with_the_key_by_team_with_its_properties_and_time() {
    run(async {
        let (host, received) = posthog_here();
        let posthog = PostHog::new(&format!("{host}/"), "phc_test");
        let event = weft_testkit::analytics::event("signed_in");
        posthog.capture(vec![event]).await.unwrap();
        let (path, body) = received.recv().unwrap();
        assert_eq!(path, "/batch/");
        assert_eq!(body["api_key"], "phc_test");
        let sent = &body["batch"][0];
        assert_eq!(
            (sent["event"].as_str(), sent["distinct_id"].as_str()),
            (Some("signed_in"), Some("weft-contract"))
        );
        assert_eq!(sent["properties"]["utm_source"], "x");
        assert_eq!(sent["timestamp"], "1970-01-01T00:00:01.000Z");
    });
}

#[test]
fn says_when_posthog_is_out_of_reach() {
    run(async {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let posthog = PostHog::new(&format!("http://{closed}"), "phc_test");
        let refused = posthog.capture(vec![weft_testkit::analytics::event("x")]).await;
        assert!(matches!(refused, Err(AnalyticsError::Unavailable(_))), "{refused:?}");
    });
}

#[test]
fn gives_up_on_a_posthog_that_takes_the_batch_and_never_answers() {
    run(async {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = silent.local_addr().unwrap();
        let posthog =
            PostHog::new(&format!("http://{address}"), "phc_test").with_limit(Duration::from_millis(300));
        let started = std::time::Instant::now();
        let refused = posthog.capture(vec![weft_testkit::analytics::event("x")]).await;
        assert!(matches!(refused, Err(AnalyticsError::Unavailable(_))), "{refused:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
        drop(silent);
    });
}

weft_testkit::analytics_contract!(async here(), run);

#[test]
fn never_follows_a_redirect_off_its_host() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let sent = PostHog::new(&vendor.url, "phc_key")
            .capture(vec![weft_testkit::analytics::event("signed_in")])
            .await;
        assert!(sent.is_err(), "{sent:?}");
        vendor.assert_nothing_followed();
    });
}
