//! The buffer for lines from servers and its loop: what is taken of what servers send, what is dropped and told of, and
//! that neither buffer holds up the other.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_adapter_fakes::RecordingControlPlaneLog;
use weft_domain::log_line::{
    LeavingLine, Level::Debug, Level::Error, Level::Info, Level::Warn, Origin, Program,
};
use weft_ports::{ControlPlaneLog, ControlPlaneLogError};
use weft_testkit::{TracedEvent, traced_through};

use super::*;
use crate::http::tests::state;
use crate::posthog_logs::{BATCH, STAYS, WAITING, send_on};
use crate::telemetry::subscriber;

/// How often the threads start giving: the loop tells of dropped lines while they do once in each.
const ROUNDS: u64 = 10;
const NO_MODULE: &str = "no module of Weft's wrote";

fn server(name: &str) -> ServerId {
    ServerId::parse(name).unwrap()
}

fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(1_766_000_000_000 + millis)
}

fn line(level: log_line::Level, message: &str) -> LogLine {
    LogLine {
        at: at(0),
        level,
        origin: Origin::of_server(Program::Agent, "weft_agent", "0.1.14").unwrap(),
        request_id: None,
        message: message.to_owned(),
        fields: Vec::new(),
    }
}

fn messages(log: &RecordingControlPlaneLog) -> Vec<String> {
    log.sent().iter().map(|line| line.message().to_owned()).collect()
}

/// What standard error was told of servers' lines: how many were dropped, and why.
fn told(events: &[TracedEvent]) -> Vec<(u64, &str)> {
    let of_servers = |event: &TracedEvent| {
        (event.target.as_str(), event.level.as_str(), event.message())
            == (STAYS, "WARN", "servers' log lines were dropped, not sent to PostHog")
    };
    assert!(events.iter().all(of_servers), "{events:?}");
    events
        .iter()
        .map(|event| (event.fields["lines"].parse().unwrap(), event.fields["why"].as_str()))
        .collect()
}

/// A PostHog that refuses every other batch, and what it took and was sent.
#[derive(Debug, Clone, Default)]
struct EveryOther {
    batches: Arc<Mutex<Vec<usize>>>,
    taken: Arc<AtomicUsize>,
}

impl ControlPlaneLog for EveryOther {
    async fn send(&self, lines: Vec<LeavingLine>) -> Result<(), ControlPlaneLogError> {
        let mut batches = self.batches.lock().unwrap();
        batches.push(lines.len());
        if batches.len().is_multiple_of(2) {
            return Err(ControlPlaneLogError::NotTaken("PostHog answered 503".to_owned()));
        }
        self.taken.fetch_add(lines.len(), Ordering::Relaxed);
        Ok(())
    }
}

/// `specs/tla/LogsLeaving.tla`, `EachLineAccounted` and `EveryLineSettles`.
#[tokio::test(start_paused = true)]
async fn every_line_given_from_many_threads_is_sent_or_told_of() {
    let (lines, kept) = ServerLines::taken_from(Level::INFO);
    let lines = Arc::new(lines);
    // More than there is room for while nothing takes them out, so that some find it full.
    for _ in 0..WAITING + 50 {
        lines.give(&server("srv_first"), line(Warn, "again"), at(0));
    }
    let log = EveryOther::default();
    let work = async {
        let sending = send_on(kept, log.clone());
        let giving = async {
            for round in 0..ROUNDS {
                // Two threads for each server, 3,000 lines from each: past the server's limit, whoever comes first.
                let threads = (0..8).map(|thread| {
                    let lines = Arc::clone(&lines);
                    tokio::task::spawn_blocking(move || {
                        for n in 0..3_000 {
                            let now = at(round * 120_000);
                            lines.give(&server(&format!("srv_{}", thread / 2)), line(Warn, "again"), now);
                            if n % 100 == 0 {
                                lines.count_dropped(NO_MODULE, 2);
                            }
                        }
                    })
                });
                for thread in threads.collect::<Vec<_>>() {
                    thread.await.unwrap();
                }
                // Until all that is left is told of, and it may tell again as soon as the next round has begun.
                tokio::time::sleep(Duration::from_secs(180)).await;
            }
        };
        tokio::select! {
            () = sending => panic!("it ended while there is a way in"),
            () = giving => {}
        }
    };
    let ((), events) = traced_through(work).await;
    let told = told(&events);
    let given = WAITING + 50 + usize::try_from(ROUNDS).unwrap() * 8 * (3_000 + 30 * 2);
    let dropped: u64 = told.iter().map(|(lines, _)| lines).sum();
    let sent = log.taken.load(Ordering::Relaxed);
    assert_eq!(sent + usize::try_from(dropped).unwrap(), given, "{sent} were sent, and told of: {told:?}");
    assert!(log.batches.lock().unwrap().iter().all(|lines| *lines <= BATCH));
    let refused = "servers' log lines were not taken: PostHog answered 503";
    for why in ["1024 waited already", "their servers had sent 2400 in a minute already", NO_MODULE, refused]
    {
        assert!(told.iter().any(|(_, said)| said.contains(why)), "`{why}`: {told:?}");
    }
    assert!(told.iter().all(|(_, said)| !said.contains("srv_")), "it names no server: {told:?}");
}

#[tokio::test(start_paused = true)]
async fn takes_2400_lines_at_once_from_each_server_and_40_more_each_second() {
    let (lines, mut kept) = ServerLines::taken_from(Level::INFO);
    let mut taken_of = |name: &str, given: usize, now: Timestamp| {
        let mut taken = 0;
        for _ in 0..given {
            lines.give(&server(name), line(Warn, "again"), now);
            // Taken out at once, so that none finds the buffer full.
            taken += usize::from(kept.lines.try_recv().is_ok());
        }
        taken
    };
    assert_eq!(taken_of("srv_loud", 3_000, at(0)), 2_400);
    assert_eq!(taken_of("srv_quiet", 2_400, at(0)), 2_400, "one past its limit takes nothing from another");
    assert_eq!(taken_of("srv_loud", 100, at(1_000)), 40);
    assert_eq!(taken_of("srv_loud", 3_000, at(61_000)), 2_400, "a minute on");
}

#[tokio::test(start_paused = true)]
async fn leaves_out_a_line_below_the_level_and_neither_counts_it_nor_spends_the_rate_on_it() {
    let (lines, kept) = ServerLines::taken_from(Level::WARN);
    assert_eq!(lines.level(), Warn);
    for _ in 0..3_000 {
        lines.give(&server("srv_1"), line(Info, "some news"), at(0));
        lines.give(&server("srv_1"), line(Debug, "a detail"), at(0));
    }
    lines.give(&server("srv_1"), line(Warn, "a warning"), at(0));
    lines.give(&server("srv_1"), line(Error, "an error at 10.0.0.7"), at(0));
    drop(lines);
    let log = RecordingControlPlaneLog::default();
    let ((), events) = traced_through(send_on(kept, log.clone())).await;
    assert_eq!(messages(&log), ["a warning", "an error at [address]"], "through `LogLine::leaving`");
    assert_eq!(told(&events), []);
}

#[tokio::test(start_paused = true)]
async fn says_the_one_reason_there_is_or_how_many_were_dropped_for_each() {
    let (lines, kept) = ServerLines::taken_from(Level::WARN);
    lines.count_dropped(NO_MODULE, 3);
    lines.count_dropped("nothing was", 0);
    drop(lines);
    let ((), events) = traced_through(send_on(kept, RecordingControlPlaneLog::default())).await;
    assert_eq!(told(&events), [(3, NO_MODULE)]);

    let (lines, kept) = ServerLines::taken_from(Level::WARN);
    for n in 0..2_405 {
        lines.give(&server("srv_1"), line(Warn, &n.to_string()), at(0));
    }
    lines.count_dropped(NO_MODULE, 3);
    drop(lines);
    let ((), events) = traced_through(send_on(kept, RecordingControlPlaneLog::default())).await;
    let why = "for 1376 of them 1024 waited already, for 3 no module of Weft's wrote, and for 5 their servers had sent \
               2400 in a minute already";
    assert_eq!(told(&events), [(1_384, why)]);
}

#[tokio::test(start_paused = true)]
async fn a_full_buffer_leaves_the_other_its_room() {
    let (subscriber, _events, switch) = subscriber();
    let _here = tracing::subscriber::set_default(subscriber);
    let own = switch.on(Level::WARN).unwrap();
    let (lines, servers) = ServerLines::taken_from(Level::WARN);
    for _ in 0..WAITING + 1 {
        lines.give(&server("srv_1"), line(Warn, "a server's"), at(0));
    }
    tracing::warn!("the control plane's");
    let own_log = RecordingControlPlaneLog::default();
    let _ = tokio::time::timeout(Duration::from_secs(9), send_on(own, own_log.clone())).await;
    assert_eq!(messages(&own_log), ["the control plane's"]);

    let (lines_of_another, servers_of_another) = ServerLines::taken_from(Level::WARN);
    for _ in 0..WAITING + 1 {
        tracing::warn!("the control plane's");
    }
    lines_of_another.give(&server("srv_1"), line(Warn, "a server's"), at(0));
    drop((lines, servers, lines_of_another));
    let log = RecordingControlPlaneLog::default();
    send_on(servers_of_another, log.clone()).await;
    assert_eq!(messages(&log), ["a server's"]);
}

/// A PostHog that never answers a batch with `stuck` in it, and records the others.
#[derive(Clone)]
struct StuckOn(&'static str, RecordingControlPlaneLog);

impl ControlPlaneLog for StuckOn {
    async fn send(&self, lines: Vec<LeavingLine>) -> Result<(), ControlPlaneLogError> {
        if lines.iter().any(|line| line.message() == self.0) {
            std::future::pending::<()>().await;
        }
        self.1.send(lines).await
    }
}

#[tokio::test(start_paused = true)]
async fn a_posthog_slow_with_one_loops_batch_does_not_hold_up_the_others() {
    for (stuck, sent) in [("a server's", "the control plane's"), ("the control plane's", "a server's")] {
        let (subscriber, _events, switch) = subscriber();
        let _here = tracing::subscriber::set_default(subscriber);
        let own = switch.on(Level::WARN).unwrap();
        let (state, loops) = beside(state(), Some((Level::WARN, own)));
        let lines = state.server_lines.clone().unwrap();
        tracing::warn!("the control plane's");
        lines.give(&server("srv_1"), line(Warn, "a server's"), at(0));
        let log = StuckOn(stuck, RecordingControlPlaneLog::default());
        let mut sending = tokio::task::JoinSet::new();
        for (_, kept) in loops {
            sending.spawn(send_on(kept, log.clone()));
        }
        // A batch is gathered for five seconds at most.
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert_eq!(messages(&log.1), [sent]);
        assert_eq!(sending.len(), 2, "both loops go on");
    }
}

/// What is said of either's dropped lines is in neither buffer.
#[tokio::test(start_paused = true)]
async fn never_sends_the_lines_that_tell_of_dropped_ones() {
    let (subscriber, _events, switch) = subscriber();
    let _here = tracing::subscriber::set_default(subscriber);
    let own = switch.on(Level::INFO).unwrap();
    let (state, loops) = beside(state(), Some((Level::INFO, own)));
    state.server_lines.as_ref().unwrap().count_dropped(NO_MODULE, 1);
    let log = RecordingControlPlaneLog::default();
    let mut sending = tokio::task::JoinSet::new();
    for (_, kept) in loops {
        sending.spawn(send_on(kept, log.clone()));
    }
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(messages(&log), Vec::<String>::new());
}

#[tokio::test]
async fn there_is_a_way_in_and_a_loop_only_while_the_control_plane_sends_its_own() {
    let (off, loops) = beside(state(), None);
    assert!(off.server_lines.is_none() && loops.is_empty());

    let (_subscriber, _events, switch) = subscriber();
    let (on, loops) = beside(state(), switch.on(Level::INFO).map(|own| (Level::INFO, own)));
    assert_eq!(on.server_lines.as_ref().map(|lines| lines.level()), Some(Info));
    let names: Vec<_> = loops.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["PostHog logs", "PostHog logs of servers"]);
}
