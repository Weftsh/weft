//! The layer and its loop on their own: what is kept of what is written, and what becomes of it while PostHog takes it,
//! refuses it or is not there.

use std::sync::Mutex;

use tracing::callsite::{Callsite, Identifier};
use tracing::field::FieldSet;
use tracing::metadata::Kind;
use tracing::subscriber::Interest;
use weft_adapter_fakes::RecordingControlPlaneLog;
use weft_domain::log_line::LeavingLine;
use weft_ports::ControlPlaneLogError;
use weft_testkit::{TracedEvent, traced_through};

use super::*;
use crate::telemetry::subscriber;

/// What is kept from `from` on while `code` runs, and nothing after.
fn kept_of(from: Level, code: impl FnOnce()) -> Kept {
    let (subscriber, _events, switch) = subscriber();
    let kept = switch.on(from).unwrap();
    tracing::subscriber::with_default(subscriber, code);
    kept
}

/// What is sent of the lines `code` writes, from level `from`.
async fn sent_of(from: Level, code: impl FnOnce()) -> Vec<LeavingLine> {
    let log = RecordingControlPlaneLog::default();
    send_on(kept_of(from, code), log.clone()).await;
    log.sent()
}

fn messages(lines: &[LeavingLine]) -> Vec<&str> {
    lines.iter().map(LeavingLine::message).collect()
}

/// A PostHog that takes nothing, and how many lines each batch it was sent had, and when.
#[derive(Debug, Clone, Default)]
struct Refusing(Arc<Mutex<Vec<(usize, Instant)>>>);

impl ControlPlaneLog for Refusing {
    async fn send(&self, lines: Vec<LeavingLine>) -> Result<(), ControlPlaneLogError> {
        self.0.lock().unwrap().push((lines.len(), Instant::now()));
        Err(ControlPlaneLogError::NotTaken("PostHog answered 401".to_owned()))
    }
}

impl Refusing {
    fn batches(&self) -> Vec<usize> {
        self.0.lock().unwrap().iter().map(|(lines, _)| *lines).collect()
    }
}

/// What standard error was told of dropped lines.
fn told(events: &[TracedEvent]) -> Vec<(&str, &str)> {
    let of_dropped = |event: &TracedEvent| {
        (event.target.as_str(), event.level.as_str(), event.message())
            == (STAYS, "WARN", "log lines were dropped, not sent to PostHog")
    };
    assert!(events.iter().all(of_dropped), "{events:?}");
    events.iter().map(|event| (event.fields["lines"].as_str(), event.fields["why"].as_str())).collect()
}

/// A line of a library, as `hyper` would write it.
fn a_librarys_line() {
    struct Library;
    static LIBRARY: Library = Library;
    static LINE: Metadata<'static> = Metadata::new(
        "event",
        "hyper::proto",
        Level::ERROR,
        None,
        None,
        Some("hyper::proto"),
        FieldSet::new(&["message"], Identifier(&LIBRARY)),
        Kind::EVENT,
    );
    impl Callsite for Library {
        fn set_interest(&self, _: Interest) {}
        fn metadata(&self) -> &Metadata<'_> {
            &LINE
        }
    }
    let message = LINE.fields().field("message").unwrap();
    let said: &dyn tracing::Value = &"a library's";
    Event::dispatch(&LINE, &LINE.fields().value_set(&[(&message, Some(said))]));
}

#[tokio::test]
async fn sends_a_line_with_its_time_level_module_release_and_the_id_of_its_request() {
    let before = SystemClock.now();
    let lines = sent_of(Level::WARN, || {
        tracing::info_span!("request", id = "req_4x7k", method = "GET").in_scope(|| {
            tracing::info_span!("job", id = "job_1").in_scope(|| {
                tracing::error!(status = 503_u16, left = 2_u64, error = "at 10.0.0.7", "a request failed");
            });
        });
        tracing::warn!("in no request");
    })
    .await;
    let [failed, outside] = lines.as_slice() else { panic!("two lines: {lines:?}") };
    assert!(failed.at() >= before && failed.at() <= SystemClock.now());
    assert_eq!(failed.level(), log_line::Level::Error);
    assert_eq!(failed.module(), "weft_control_plane::posthog_logs::tests");
    assert_eq!(failed.release(), weft_contracts::release());
    assert_eq!(failed.request_id(), Some("req_4x7k"));
    assert_eq!(failed.message(), "a request failed");
    // Through `LogLine::leaving`: a field that is not on its list stays, and an address goes.
    let error = FieldValue::Text("at [address]".to_owned());
    assert_eq!(failed.fields(), [("status", FieldValue::Whole(503)), ("error", error)]);
    assert_eq!((outside.message(), outside.request_id()), ("in no request", None));
}

/// A line of each kind there is.
fn one_of_each() {
    tracing::error!("an error");
    tracing::warn!("a warning");
    news();
    a_librarys_line();
}

fn news() {
    tracing::info!("some news");
    tracing::info!(target: telemetry::TARGET, event = "job.finished", project = "prj_shop");
}

#[tokio::test]
async fn sends_from_its_level_on_and_neither_a_librarys_line_nor_telemetry() {
    assert_eq!(messages(&sent_of(Level::ERROR, one_of_each).await), ["an error"]);
    assert_eq!(messages(&sent_of(Level::WARN, one_of_each).await), ["an error", "a warning"]);
    assert_eq!(messages(&sent_of(Level::INFO, one_of_each).await), ["an error", "a warning", "some news"]);
}

#[tokio::test]
async fn keeps_nothing_until_it_is_turned_on() {
    let (subscriber, _events, switch) = subscriber();
    let kept = tracing::subscriber::with_default(subscriber, || {
        tracing::error!("before");
        let kept = switch.on(Level::INFO).unwrap();
        tracing::error!("after");
        kept
    });
    drop(switch);
    let log = RecordingControlPlaneLog::default();
    send_on(kept, log.clone()).await;
    assert_eq!(messages(&log.sent()), ["after"]);
}

#[tokio::test(start_paused = true)]
async fn drops_and_counts_a_line_that_finds_the_buffer_full_and_sends_the_rest_in_batches() {
    let kept = kept_of(Level::WARN, || {
        for _ in 0..WAITING + 6 {
            tracing::warn!("again");
        }
    });
    let log = Refusing::default();
    let ((), events) = traced_through(send_on(kept, log.clone())).await;
    let batches = log.batches();
    assert_eq!((batches.len(), batches.iter().sum::<usize>()), (11, WAITING), "each once: {batches:?}");
    assert!(batches.iter().all(|lines| *lines <= BATCH), "{batches:?}");
    let first = "for 6 of them 1024 waited already, and for 100 the control plane's log lines were not taken: \
                 PostHog answered 401";
    assert_eq!(told(&events), [("106", first)], "all in the same minute");
}

#[tokio::test(start_paused = true)]
async fn sends_within_five_seconds_and_tells_of_what_was_not_taken_once_a_minute_until_all_is_told() {
    let (subscriber, _events, switch) = subscriber();
    let layer = tracing::Dispatch::new(subscriber);
    let kept = switch.on(Level::WARN).unwrap();
    let log = Refusing::default();
    let start = Instant::now();
    let work = async {
        let writes = async {
            // A line a second for half a minute, then nothing.
            // ast-grep-ignore: test-wait-counted-in-looks -- what is written, on a paused clock: it waits for nothing.
            for _ in 0..30 {
                tracing::dispatcher::with_default(&layer, || tracing::warn!("again"));
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            tokio::time::sleep(Duration::from_secs(120)).await;
        };
        tokio::select! {
            () = send_on(kept, log.clone()) => panic!("it ended while the layer is there"),
            () = writes => {}
        }
    };
    let ((), events) = traced_through(work).await;
    let sent = log.0.lock().unwrap().clone();
    assert_eq!(sent.iter().map(|(lines, _)| lines).sum::<usize>(), 30, "each once: {sent:?}");
    assert!(sent.len() >= 6, "at least every five seconds: {sent:?}");
    assert!(sent[0].1 - start <= GATHERED_FOR + Duration::from_millis(10));
    let counts: Vec<usize> = told(&events).iter().map(|(lines, _)| lines.parse().unwrap()).collect();
    assert_eq!((counts.len(), counts.iter().sum::<usize>()), (2, 30), "then all of the rest: {events:?}");
}

#[tokio::test(start_paused = true)]
async fn never_sends_the_line_that_tells_of_dropped_ones() {
    let (subscriber, _events, switch) = subscriber();
    let _here = tracing::subscriber::set_default(subscriber);
    let kept = switch.on(Level::INFO).unwrap();
    tracing::warn!("the only one");
    let log = Refusing::default();
    let sending = tokio::time::timeout(Duration::from_secs(600), send_on(kept, log.clone()));
    assert!(sending.await.is_err(), "it goes on for as long as the layer is there");
    assert_eq!(log.batches(), [1]);
}
