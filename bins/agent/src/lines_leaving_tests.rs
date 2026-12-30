use std::sync::mpsc::channel;

use serde_json::{Value, json};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::Agent;
use crate::claimed::beside_a_job::{SOON, assigned, soon};
use crate::claimed::tests::{agent_of, answering};
use crate::lines::subscriber;

/// Each batch a control plane took, as it was sent.
type Took = Arc<Mutex<Vec<Value>>>;

/// A control plane that answers batches with `status` and `body`, and an agent of its own that sends it none by itself.
fn agent_told(data: &TempDir, status: u16, body: &'static str) -> (Agent, Took) {
    let took = Took::default();
    let takes = Arc::clone(&took);
    let url = answering(move |first, sent| {
        assert!(first.starts_with("POST /v1/agent/weft-lines "), "{first}");
        takes.lock().unwrap().push(serde_json::from_str(sent).unwrap());
        (status, body.to_owned())
    });
    (agent_of(data, &url, weft_adapter_fakes::ScriptedRunner::default(), Arc::default()), took)
}

fn on() -> LinesLeaving {
    let lines = LinesLeaving::default();
    lines.told_by_a_claim(Some(LinesFrom::Info));
    lines
}

/// The messages that wait after `code`, each line it writes heard by `lines`.
fn waiting_after(lines: &LinesLeaving, code: impl FnOnce()) -> Vec<String> {
    weft_testkit::heard_by(subscriber(lines.clone()), code);
    lines.held().waiting.iter().map(|line| line.message.clone()).collect()
}

fn warns(message: &str) {
    tracing::warn!("{message}");
}

fn informs(message: &str) {
    tracing::info!("{message}");
}

/// A line longer than one may be, by the text of a field that may leave.
fn says_too_much() {
    tracing::warn!(error = "x".repeat(LARGEST_LINE), "too long");
}

fn dropped(lines: &LinesLeaving) -> Vec<(&'static str, u64)> {
    lines.held().dropped.clone().into_iter().collect()
}

#[test]
fn keeps_nothing_until_a_claim_names_a_level_and_lets_go_of_what_waits_once_told_to_stop() {
    let lines = LinesLeaving::default();
    assert!(waiting_after(&lines, || tracing::error!("before")).is_empty());
    lines.told_by_a_claim(Some(LinesFrom::Warn));
    let says = || {
        tracing::error!("an error");
        warns("a warning");
        informs("a word");
    };
    assert_eq!(waiting_after(&lines, says), ["an error", "a warning"]);
    for stop in [None, Some(LinesFrom::Unknown)] {
        lines.told_by_a_claim(Some(LinesFrom::Info));
        assert!(!waiting_after(&lines, says).is_empty());
        lines.told_by_a_claim(stop);
        assert!(waiting_after(&lines, says).is_empty(), "{stop:?}");
        lines.told_by_a_claim(Some(LinesFrom::Info));
        assert!(!waiting_after(&lines, says).is_empty());
        lines.told_by_a_batch(stop);
        assert!(waiting_after(&lines, says).is_empty(), "{stop:?}");
    }
    assert_eq!(dropped(&lines), [], "nobody is told of lines nobody asked for");
}

/// `LinesSwitch.tla`, `OnlyAClaimTurnsItOn` and `NothingFromBefore`.
#[test]
fn a_late_answer_to_a_batch_turns_nothing_on_and_a_line_begun_before_a_stop_is_not_kept_after_it() {
    let lines = on();
    let stops = lines.wants(Level::Info).unwrap();
    lines.told_by_a_claim(None);
    lines.told_by_a_batch(Some(LinesFrom::Info));
    assert_eq!(lines.wants(Level::Error), None);
    let line = LogLine {
        at: SystemClock.now(),
        level: Level::Info,
        origin: Origin::of_server(Program::Agent, "weft_agent", "0.1.0").unwrap(),
        request_id: None,
        message: "begun before".to_owned(),
        fields: Vec::new(),
    };
    lines.put(line.clone(), stops);
    lines.told_by_a_claim(Some(LinesFrom::Info));
    lines.put(line, stops);
    assert!(lines.held().waiting.is_empty());
}

#[test]
fn only_the_crates_on_the_agents_list_are_wefts_own_here() {
    for own in ["weft_agent", "weft_agent::claimed", "weft_adapter_runc::builds"] {
        assert_eq!(own_module(Some(own)), Some(own));
    }
    for other in ["h2::codec", "weft_adapter_s3", "weft_agents::x", "rustls"] {
        assert_eq!(own_module(Some(other)), None);
    }
}

#[test]
fn a_full_buffer_drops_the_new_line_and_a_line_over_16_kb_is_dropped_both_counted() {
    let lines = on();
    let waiting = waiting_after(&lines, || {
        says_too_much();
        // What never leaves takes no room: a failed job's line goes however much its build said.
        tracing::warn!(reason = "x".repeat(LARGEST_LINE), "failed");
        for n in 0..WAITING + 2 {
            informs(&format!("line {n}"));
        }
    });
    assert_eq!((waiting.len(), waiting[0].as_str()), (WAITING, "failed"));
    assert_eq!(waiting.last().unwrap(), &format!("line {}", WAITING - 2));
    assert_eq!(dropped(&lines), [(FULL, 3), (TOO_LONG, 1)]);
    assert!(FULL.starts_with(&WAITING.to_string()));
}

#[test]
fn a_batch_has_at_most_100_lines_each_with_its_spans_fields_and_cleaned() {
    let data = TempDir::new("agent-lines-batch");
    let (agent, took) = agent_told(&data, 200, r#"{"lines_from":"error"}"#);
    let lines = on();
    waiting_after(&lines, || {
        let job =
            tracing::info_span!("job", id = "job_7", kind = "build", project = "prj_1", revision = "rev_1");
        job.in_scope(|| {
            tracing::warn!(
                error = "no file `secret.txt`",
                path = "/var/x",
                project = "prj_2",
                "went \"wrong\""
            );
        });
        (0..MOST_LINES).for_each(|n| tracing::info!(n, "more"));
    });
    let mut lost = Lost::default();
    lines.send_next(&agent.client, LinesOf::Agent, &mut lost, SOON);
    lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO);
    lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO);
    let took = took.lock().unwrap().clone();
    let sizes: Vec<usize> = took.iter().map(|batch| batch["lines"].as_array().unwrap().len()).collect();
    assert_eq!(sizes, [MOST_LINES, 1], "and an empty one is not sent");
    let batch = &took[0];
    assert_eq!(
        (&batch["server"], &batch["program"], &batch["release"]),
        (&json!("srv_1"), &json!("agent"), &json!(weft_contracts::VERSION))
    );
    let mut line = batch["lines"][0].clone();
    assert!(line["at"].take().as_u64().unwrap() > 1_700_000_000_000);
    let field = |name: &str, value: &str| json!({"name": name, "value": value});
    let fields = [
        field("error", "no file [quoted]"),
        field("project", "prj_2"),
        field("id", "job_7"),
        field("kind", "build"),
        field("revision", "rev_1"),
    ];
    let module = "weft_agent::lines_leaving::tests";
    let expected =
        json!({"at": null, "level": "warn", "module": module, "message": "went [quoted]", "fields": fields});
    assert_eq!(line, expected);
    assert_eq!(lines.wants(Level::Warn), None, "the answer's level holds from then on");
}

#[test]
fn a_batch_that_is_not_taken_is_never_sent_again_and_told_of_once_a_minute_in_a_line_that_stays() {
    let data = TempDir::new("agent-lines-429");
    let held_back = r#"{"code":"rate_limited","message":"try again in 1 second"}"#;
    let (agent, took) = agent_told(&data, 429, held_back);
    let lines = on();
    waiting_after(&lines, || {
        informs("one");
        informs("two");
        says_too_much();
    });
    let mut lost = Lost::default();
    let ((), told) =
        weft_testkit::traced(|| lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO));
    let [told] = told.as_slice() else { panic!("{told:?}") };
    assert_eq!(told.fields["lines"], "3");
    assert_eq!(told.fields["why"], "1: they were longer than 16 KB; 2: try again in 1 second");
    assert_eq!(took.lock().unwrap().len(), 1);
    // The next one within the minute is counted, and told of once that has passed.
    waiting_after(&lines, || tracing::info!("three"));
    let ((), quiet) =
        weft_testkit::traced(|| lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO));
    assert!(quiet.is_empty(), "{quiet:?}");
    lost.told = Instant::now().checked_sub(TOLD_EVERY);
    // On the thread that sends, as it is on a server.
    let waiting = waiting_after(&lines, || {
        std::thread::scope(|scope| {
            scope.spawn(|| {
                SENDS.set(true);
                weft_testkit::heard_by(subscriber(lines.clone()), || {
                    lines.send_next(&agent.client, LinesOf::Agent, &mut lost, Duration::ZERO);
                });
            });
        });
    });
    assert!(waiting.is_empty(), "{waiting:?}");
    assert_eq!((lost.lines, lines.wants(Level::Info).is_some()), (0, true));
}

#[test]
fn once_the_thread_that_sends_has_ended_nothing_is_kept_and_jobs_go_on() {
    let data = TempDir::new("agent-lines-ended");
    let url = answering(|first, _| {
        let claimed = json!({"job": assigned("rev_1"), "lines_from": "info"});
        (200, if first.contains("/claim ") { claimed } else { json!({"routes": []}) }.to_string())
    });
    let agent = agent_of(&data, &url, weft_adapter_fakes::ScriptedRunner::default(), Arc::default());
    let lines = on();
    agent.lines.set(lines.clone()).unwrap();
    lines.no_longer_sent(LinesOf::Agent);
    let waiting = waiting_after(&lines, || {
        assert!(agent.run_once().unwrap().unwrap().reported);
    });
    assert!(waiting.is_empty(), "{waiting:?}");
}

#[test]
fn a_control_plane_that_never_answers_a_batch_holds_up_no_job() {
    let data = TempDir::new("agent-lines-unanswered");
    let (asked, asks) = channel();
    let url = answering(move |first, _| {
        if first.contains("/weft-lines ") {
            asked.send(()).unwrap();
            std::thread::park_timeout(SOON * 4);
        }
        let claimed = json!({"job": assigned("rev_1"), "lines_from": "info"});
        (200, if first.contains("/claim ") { claimed } else { json!({"routes": []}) }.to_string())
    });
    let agent = agent_of(&data, &url, weft_adapter_fakes::ScriptedRunner::default(), Arc::default());
    let lines = LinesLeaving::default();
    agent.sends_lines(&lines);
    weft_testkit::heard_by(subscriber(lines.clone()), || {
        agent.run_once().unwrap();
        (0..WAITING * 2).for_each(|n| tracing::info!(n, "more than fit"));
        Limit::of(SOON).recv(&asks).expect("a full batch goes at once");
        let limit = Limit::of(SOON);
        let done = agent.run_once().unwrap().unwrap();
        assert!(done.reported && done.outcome.is_ok(), "{done:?}");
        assert!(!limit.is_over(), "the job took {:?} beside a call that takes 10 s", limit.ran());
    });
    assert!(asks.try_recv().is_err(), "one call at a time");
    soon("the lines past those that fit are counted", || !dropped(&lines).is_empty());
}

#[path = "lines_leaving_markers_tests.rs"]
mod markers;

#[path = "router_lines_tests.rs"]
mod routers;
