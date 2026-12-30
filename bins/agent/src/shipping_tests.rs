use std::io::{BufRead as _, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;

use weft_adapter_fakes::MemoryRuntime;
use weft_contracts::LogBatch;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::client::Client;
use crate::kept_file::tests::{unreadable, warned_of};

const WORKER: &str = "prj_1.rev_1.worker";

/// What the control plane answers a batch.
#[derive(Clone, Copy)]
enum Answer {
    Takes,
    Refuses,
    IsAway,
}

/// An agent whose worker printed `text`.
fn printed(data: &TempDir, text: &str) -> (crate::Agent, Arc<MemoryRuntime>) {
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = crate::tests::stranded(data, Arc::clone(&runtime));
    assert!(agent.run_once().is_err(), "the control plane is out of reach, and the worker runs");
    runtime.print(WORKER, text);
    (agent, runtime)
}

/// One turn of `agent`'s against a control plane that answers its batches with `answers`, one each: what each said.
fn turn(agent: &mut crate::Agent, data: &TempDir, answers: &[Answer]) -> Vec<Vec<String>> {
    let listener = weft_testkit::listener();
    let base = format!("http://{}", listener.local_addr().unwrap());
    agent.client = Client::new(&base, "token", "srv_1", (None, None), None, data.path());
    std::thread::scope(|scope| {
        let heard = scope.spawn(move || answers.iter().map(|answer| batch(&listener, *answer)).collect());
        agent.ship_logs();
        heard.join().unwrap()
    })
}

/// The lines of the next batch `listener` is sent, answered with `answer`.
fn batch(listener: &TcpListener, answer: Answer) -> Vec<String> {
    let (stream, _) = listener.accept().unwrap();
    let mut reader = std::io::BufReader::new(&stream);
    let (mut length, mut header) = (0, String::new());
    while reader.read_line(&mut header).unwrap() > 2 {
        if let Some(said) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = said.trim().parse().unwrap();
        }
        header.clear();
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let (status, body_out) = match answer {
        Answer::Takes => ("200 OK", r#"{"kept":1}"#),
        Answer::Refuses => ("400 Bad Request", r#"{"code":"invalid_input","message":"no such text"}"#),
        Answer::IsAway => ("503 Service Unavailable", r#"{"code":"unavailable","message":"no database"}"#),
    };
    let head =
        format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body_out.len());
    (&stream).write_all((head + body_out).as_bytes()).unwrap();
    let batch: LogBatch = serde_json::from_slice(&body).unwrap();
    batch.lines.iter().map(|line| line.text.to_string()).collect()
}

/// The whole log this server keeps of the project.
fn whole_log(data: &TempDir) -> String {
    std::fs::read_dir(data.path().join(weft_contracts::WHOLE_LOG_DIR).join("prj_1"))
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect()
}

fn lines(count: usize, line: impl Fn(usize) -> String) -> String {
    (0..count).map(|n| line(n) + "\n").collect()
}

#[test]
fn a_call_carries_a_thousand_lines_at_most_and_no_more_than_the_control_plane_reads() {
    let collected = |text: String| {
        let mut collected = Collected {
            lines: Vec::new(),
            marks: VecDeque::new(),
            taken: 0,
            begun: BTreeMap::new(),
            held: BTreeSet::new(),
        };
        let read = (0, (text.clone(), text.len() as u64));
        collected.output(WORKER, ("prj_1", "rev_1", "worker"), &BTreeMap::new(), read, 1);
        collected
    };
    let short = collected(lines(2_500, |n| n.to_string()));
    assert_eq!(short.batches(), [0..1_000, 1_000..2_000, 2_000..2_500]);
    // A control character is six bytes on the wire: 700 lines of them were 16 MB in one call, refused every turn.
    let long = collected(lines(700, |n| format!("{n}{}", "\u{1}".repeat(4_000))));
    let batches = long.batches();
    assert_eq!(batches.iter().map(Range::len).sum::<usize>(), 700, "each line in one call");
    for batch in batches {
        let bytes = serde_json::to_vec(&long.lines[batch]).unwrap().len();
        assert!(bytes <= MOST_BYTES + 1, "{bytes}");
    }
}

#[test]
fn sends_only_what_was_not_taken_once_the_control_plane_is_back() {
    let data = TempDir::new("agent-ship-rest");
    let (mut agent, _runtime) = printed(&data, &lines(1_500, |n| format!("line {n}")));
    let first = turn(&mut agent, &data, &[Answer::Takes, Answer::IsAway]);
    assert_eq!(first.iter().map(Vec::len).collect::<Vec<_>>(), [1_000, 500]);
    let second = turn(&mut agent, &data, &[Answer::Takes]);
    assert_eq!((second[0].len(), second[0][0].as_str()), (500, "line 1000"), "none of what was taken again");
    assert!(agent.apps.collect_logs(0).lines.is_empty(), "and all of it once");
}

/// One line refused held back every later line of every app on the server, for good.
#[test]
fn passes_over_what_the_control_plane_refuses_and_says_so_once() {
    let data = TempDir::new("agent-ship-refused");
    let (mut agent, runtime) = printed(&data, "refused\n");
    turn(&mut agent, &data, &[Answer::Refuses]);
    runtime.print(WORKER, "after\0 it\n");
    let next = turn(&mut agent, &data, &[Answer::Takes]);
    let said = "weft: the control plane does not take some lines printed here (1 of them: no such text); this \
                server's whole log has them";
    assert_eq!(next, [[said, "after it"]]);
    let kept = whole_log(&data);
    assert!(kept.contains("refused"), "{kept}");
}

#[test]
fn sends_what_the_control_plane_keeps_of_a_long_line_and_keeps_all_of_it_here() {
    let data = TempDir::new("agent-ship-long");
    let long = "x".repeat(weft_contracts::LONGEST_LINE) + " and its end";
    let (mut agent, _runtime) = printed(&data, &format!("{long}\n"));
    let sent = turn(&mut agent, &data, &[Answer::Takes]);
    assert_eq!(sent, [["x".repeat(weft_contracts::LONGEST_LINE)]]);
    assert!(whole_log(&data).contains(&long), "the server's own log cuts nothing (decision 0085)");
}

#[test]
fn says_nothing_of_its_own_note_refused_in_turn() {
    let data = TempDir::new("agent-ship-refused-note");
    let (mut agent, _runtime) = printed(&data, "refused\n");
    turn(&mut agent, &data, &[Answer::Refuses]);
    turn(&mut agent, &data, &[Answer::Refuses]);
    assert!(
        agent.apps.collect_logs(0).lines.is_empty(),
        "a control plane that takes nothing is told nothing more"
    );
}

#[test]
fn knows_where_each_line_ends_only_where_every_byte_was_text() {
    let ends = |text, from, next| line_ends(text, from, next).map(Iterator::collect::<Vec<_>>);
    assert_eq!(ends("ab\nc\n", 10, 15), Some(vec![13, 15]));
    assert_eq!(ends("a\n", 100, 2), Some(vec![2]), "a file started again is read from its start");
    assert_eq!(ends("\u{fffd}\n", 0, 2), None, "a byte that is no text was read as three");
    assert_eq!(ends("", 7, 7), Some(Vec::new()));
}

/// A minute that was not to be read was taken for one that holds no lines: it was removed unsent.
#[test]
fn a_minute_of_the_access_log_that_cannot_be_read_waits_and_holds_up_no_other() {
    let data = TempDir::new("agent-ship-unread-minute");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = crate::tests::stranded(&data, runtime);
    let folder = data.path().join(ACCESS_LOG_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let minute = |n: usize| folder.join(format!("{}.json", n * 60_000));
    let holds = |n: usize| {
        let line = AgentLogLine {
            project: "prj_1".to_owned(),
            revision: "rev_1".to_owned(),
            process: ACCESS_PROCESS.to_owned(),
            at: 60_000,
            text: format!("minute {n}"),
        };
        serde_json::to_vec(&[line]).unwrap()
    };
    // As many as a turn sends, all of them older than the one that can be read.
    (1..=ACCESS_MINUTES_A_TURN).for_each(|n| unreadable(&minute(n)));
    std::fs::write(minute(11), holds(11)).unwrap();
    let turn = || {
        let collected = agent.apps.collect_logs(0);
        let said: Vec<String> = collected.lines.iter().map(|line| line.text.clone()).collect();
        agent.apps.sent(collected);
        said
    };
    let (said, events) = traced(turn);
    assert_eq!(said, ["minute 11"]);
    assert!(!minute(11).exists(), "sent, it goes");
    assert_eq!((warned_of(&events, &minute(1)), events.len()), (1, 1), "one line for them all: {events:?}");
    assert_eq!(events[0].fields["unread"], "10");

    // Each is still there, and one that can be read again is sent.
    (1..=ACCESS_MINUTES_A_TURN).for_each(|n| assert!(minute(n).is_symlink(), "minute {n} was removed"));
    std::fs::remove_file(minute(3)).unwrap();
    std::fs::write(minute(3), holds(3)).unwrap();
    assert_eq!(turn(), ["minute 3"]);
    assert!(turn().is_empty(), "once");
}

#[test]
fn a_minute_of_the_access_log_that_cannot_be_read_is_said_once_a_minute() {
    let data = TempDir::new("agent-ship-unread-said");
    let agent = crate::tests::stranded(&data, Arc::new(MemoryRuntime::default()));
    let folder = data.path().join(ACCESS_LOG_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let minute = |n: usize| folder.join(format!("{}.json", n * 60_000));
    unreadable(&minute(2));
    let said = |now_ms: u64| traced(|| agent.apps.sent(agent.apps.collect_logs(now_ms))).1;
    assert_eq!(said(0).len(), 1);
    unreadable(&minute(1));
    assert!(said(59_999).is_empty(), "one line a minute, whichever files they are");
    let events = said(60_000);
    assert_eq!((warned_of(&events, &minute(1)), events.len()), (1, 1), "of the oldest: {events:?}");
    assert_eq!(events[0].fields["unread"], "2");

    // A clock set back a minute does not silence it.
    assert_eq!(said(0).len(), 1);
    assert!(said(1).is_empty());
}
