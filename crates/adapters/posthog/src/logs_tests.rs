use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use weft_domain::Timestamp;
use weft_domain::log_line::{FieldValue, Level, LogLine};
use weft_testkit::control_plane_log::line;

use super::*;

const KEY: &str = "phc_test";

/// One request as it came in: its request line and headers in lower case, and its body.
struct Sent {
    head: String,
    body: Value,
}

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// A PostHog on this machine that answers every request with `status`, and hands over what it was sent.
fn posthog_answering(status: &'static str) -> (PostHog, Receiver<Sent>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut head).unwrap(), 0, "the request ended in its head: {head}");
            }
            let head = head.to_ascii_lowercase();
            let length = head.lines().find_map(|line| line.strip_prefix("content-length:")).unwrap();
            let mut body = vec![0; length.trim().parse().unwrap()];
            reader.read_exact(&mut body).unwrap();
            sent.send(Sent { head, body: serde_json::from_slice(&body).unwrap() }).unwrap();
            let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = (&stream).write_all(answer.as_bytes());
        }
    });
    (PostHog::new(&host, KEY), received)
}

/// The next request. It came in before its sender was answered, so one that is not here soon was never sent.
fn arrived(received: &Receiver<Sent>) -> Sent {
    received.recv_timeout(Duration::from_secs(5)).expect("a request was sent")
}

async fn here() -> (PostHog, Receiver<Sent>) {
    posthog_answering("200 OK")
}

weft_testkit::control_plane_log_contract!(async here(), run);

/// Sends one line to `posthog`, which must not take it, and answers why: never with the key or the line in it.
async fn why_not_taken(posthog: &PostHog) -> String {
    let Err(refused) = posthog.send(vec![line("marker of a line")]).await else {
        panic!("the line was taken");
    };
    let why = format!("{refused} {refused:?}");
    for held_back in [KEY, "marker", "req_4x7k", "weft-contract"] {
        assert!(!why.contains(held_back), "{held_back} is in {why}");
    }
    why
}

/// A line of `level` with the fields given, written at 1,500 ms.
fn written(level: Level, request_id: Option<&str>, fields: Vec<(&str, FieldValue)>) -> LogLine {
    LogLine {
        at: Timestamp::from_millis(1_500),
        level,
        module: "weft_control_plane::errors",
        release: "1.2.3",
        request_id: request_id.map(str::to_owned),
        message: "the store did not answer".to_owned(),
        fields: fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(),
    }
}

#[test]
fn sends_one_request_a_batch_with_the_key_in_its_header_alone() {
    run(async {
        let (posthog, received) = here().await;
        posthog.send(vec![line("one"), line("two")]).await.unwrap();
        let sent = arrived(&received);
        assert!(sent.head.starts_with("post /i/v1/logs http/1.1\r\n"), "{}", sent.head);
        assert!(sent.head.contains("\r\nauthorization: bearer phc_test\r\n"), "{}", sent.head);
        assert!(sent.head.contains("\r\ncontent-type: application/json"), "{}", sent.head);
        assert!(!sent.body.to_string().contains(KEY), "{}", sent.body);
        let records = sent.body["resourceLogs"][0]["scopeLogs"][0]["logRecords"].as_array().unwrap();
        let said: Vec<_> = records.iter().map(|record| &record["body"]["stringValue"]).collect();
        assert_eq!(said, ["one", "two"]);
        assert!(received.try_recv().is_err(), "a batch is one request");
    });
}

#[test]
fn sends_nothing_for_a_batch_without_lines() {
    run(async {
        let (posthog, received) = here().await;
        posthog.send(Vec::new()).await.unwrap();
        assert!(received.try_recv().is_err());
    });
}

#[test]
fn a_line_arrives_with_its_time_level_message_module_request_and_fields() {
    run(async {
        let (posthog, received) = here().await;
        let fields = vec![
            ("status", FieldValue::Whole(503)),
            ("seconds", FieldValue::Fraction(0.25)),
            ("left_out", FieldValue::Flag(true)),
            ("error", FieldValue::Text("connection refused".to_owned())),
        ];
        posthog.send(vec![written(Level::Error, Some("req_4x7k"), fields).leaving()]).await.unwrap();
        let expected = json!({ "resourceLogs": [{
            "resource": { "attributes": [
                { "key": "service.name", "value": { "stringValue": "weft-control-plane" } },
                { "key": "service.version", "value": { "stringValue": "1.2.3" } },
                { "key": "product", "value": { "stringValue": "weft" } },
            ] },
            "scopeLogs": [{ "logRecords": [{
                "timeUnixNano": "1500000000",
                "severityNumber": 17,
                "severityText": "ERROR",
                "body": { "stringValue": "the store did not answer" },
                "attributes": [
                    { "key": "module", "value": { "stringValue": "weft_control_plane::errors" } },
                    { "key": "request_id", "value": { "stringValue": "req_4x7k" } },
                    { "key": "status", "value": { "intValue": "503" } },
                    { "key": "seconds", "value": { "doubleValue": 0.25 } },
                    { "key": "left_out", "value": { "boolValue": true } },
                    { "key": "error", "value": { "stringValue": "connection refused" } },
                ],
            }] }],
        }] });
        assert_eq!(arrived(&received).body, expected);
    });
}

#[test]
fn every_level_has_its_own_severity() {
    let severity = |level| {
        let record = record(&written(level, None, Vec::new()).leaving());
        (record["severityNumber"].as_u64().unwrap(), record["severityText"].as_str().unwrap().to_owned())
    };
    let levels = [Level::Trace, Level::Debug, Level::Info, Level::Warn, Level::Error];
    let expected = [(1, "TRACE"), (5, "DEBUG"), (9, "INFO"), (13, "WARN"), (17, "ERROR")];
    assert_eq!(levels.map(severity), expected.map(|(number, text)| (number, text.to_owned())));
}

/// OTLP takes each attribute's name once.
#[test]
fn names_the_request_once_when_a_field_names_it_too() {
    let field = || vec![("request_id", FieldValue::Text("req_field".to_owned()))];
    let request_ids = |line: LogLine| {
        let record = record(&line.leaving());
        let attributes = record["attributes"].as_array().unwrap().clone();
        let named = attributes.into_iter().filter(|attribute| attribute["key"] == "request_id");
        named.map(|attribute| attribute["value"]["stringValue"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(request_ids(written(Level::Info, Some("req_line"), field())), ["req_line"]);
    assert_eq!(request_ids(written(Level::Info, None, field())), ["req_field"]);
}

#[test]
fn a_fraction_that_is_no_number_goes_as_its_word() {
    let value = |fraction| {
        let line = written(Level::Info, None, vec![("seconds", FieldValue::Fraction(fraction))]).leaving();
        record(&line)["attributes"][1]["value"].clone()
    };
    assert_eq!(value(f64::NAN), json!({ "stringValue": "NaN" }));
    assert_eq!(value(f64::INFINITY), json!({ "stringValue": "inf" }));
}

#[test]
fn lines_of_two_releases_each_arrive_under_their_own() {
    let newer = LogLine { release: "1.2.4", ..written(Level::Info, None, Vec::new()) };
    let older = written(Level::Info, None, Vec::new());
    let body = body(&[older.clone().leaving(), older.leaving(), newer.leaving()]);
    let batches = body["resourceLogs"].as_array().unwrap();
    let of_each = batches.iter().map(|batch| {
        let version = batch["resource"]["attributes"][1]["value"]["stringValue"].as_str().unwrap();
        (version, batch["scopeLogs"][0]["logRecords"].as_array().unwrap().len())
    });
    assert_eq!(of_each.collect::<Vec<_>>(), [("1.2.3", 2), ("1.2.4", 1)]);
}

#[test]
fn any_answer_of_success_is_taken() {
    run(async {
        for status in ["200 OK", "202 Accepted", "204 No Content"] {
            let (posthog, _received) = posthog_answering(status);
            posthog.send(vec![line("x")]).await.unwrap();
        }
    });
}

#[test]
fn any_other_answer_is_not_taken_and_says_which() {
    run(async {
        for status in ["401 Unauthorized", "429 Too Many Requests", "500 Internal Server Error"] {
            let (posthog, _received) = posthog_answering(status);
            let why = why_not_taken(&posthog).await;
            assert!(why.contains(&status[..3]), "{why}");
        }
    });
}

#[test]
fn says_when_nobody_answers_at_its_address() {
    run(async {
        // Bound and not listening: it refuses, and no other test can listen there while it is held.
        let held = tokio::net::TcpSocket::new_v4().unwrap();
        held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = held.local_addr().unwrap();
        let why = why_not_taken(&PostHog::new(&format!("http://{address}"), KEY)).await;
        assert!(why.to_ascii_lowercase().contains("refused"), "{why}");
    });
}

#[test]
fn gives_up_on_an_endpoint_that_never_answers() {
    run(async {
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", silent.local_addr().unwrap());
        assert_eq!(PostHog::new(&host, KEY).limit, Duration::from_secs(10));
        let started = Instant::now();
        let why = why_not_taken(&PostHog::new(&host, KEY).with_limit(Duration::from_millis(300))).await;
        assert!(why.contains("timeout"), "{why}");
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    });
}

#[test]
fn never_follows_a_redirect_off_its_host() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let why = why_not_taken(&PostHog::new(&vendor.url, KEY)).await;
        assert!(why.contains("302"), "{why}");
        vendor.assert_nothing_followed();
    });
}
