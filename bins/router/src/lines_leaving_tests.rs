use weft_testkit::{TempDir, traced, traced_through};

use super::*;
use crate::lines::subscriber;

/// What `code` has the router say, handed to the agent's socket in `data`.
fn hands_over(data: &TempDir, code: impl FnOnce()) -> LinesLeaving {
    let lines = LinesLeaving::default();
    lines.go_to(data.path().join("lines.sock"));
    weft_testkit::heard_by(subscriber(lines.clone()), code);
    lines
}

fn agent(data: &TempDir) -> UnixDatagram {
    let socket = UnixDatagram::bind(data.path().join("lines.sock")).unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

/// Each datagram that waits in `socket`, as text.
fn waits_in(socket: &UnixDatagram) -> Vec<String> {
    let mut datagram = vec![0; LARGEST_LINE * 2];
    std::iter::from_fn(|| {
        let length = socket.recv(&mut datagram).ok()?;
        Some(String::from_utf8(datagram[..length].to_vec()).unwrap())
    })
    .collect()
}

fn told(lines: &LinesLeaving) -> Vec<String> {
    traced(|| lines.tell()).1.iter().map(|event| event.fields["why"].clone()).collect()
}

fn an_app_did_not_answer() {
    let (host, at) = ("shop.acme.com", "10.0.0.7:80");
    tracing::warn!(
        host,
        project = "prj_1",
        revision = "rev_1",
        at,
        error = "refused",
        "an app did not answer"
    );
}

#[test]
fn a_line_is_handed_over_with_its_release_and_without_what_may_not_leave() {
    let data = TempDir::new("router-lines");
    let socket = agent(&data);
    let lines = hands_over(&data, || {
        an_app_did_not_answer();
        tracing::debug!("too quiet");
    });
    let sent = waits_in(&socket);
    let [sent] = sent.as_slice() else { panic!("one line: {sent:?}") };
    let line: RouterLine = serde_json::from_str(sent).unwrap();
    assert_eq!((line.release.as_str(), line.line.level.as_str()), (VERSION, "warn"));
    let names: Vec<_> = line.line.fields.iter().map(|field| field.name.to_string()).collect();
    assert_eq!(names, ["project", "revision", "error"]);
    assert!(!sent.contains("acme") && !sent.contains("10.0.0.7"), "{sent}");
    assert_eq!(told(&lines), [""; 0]);
}

#[test]
fn a_line_that_finds_no_socket_is_in_the_journal_alone_and_counted_nowhere() {
    let lines = hands_over(&TempDir::new("router-lines-off"), || tracing::error!("nobody asked"));
    assert_eq!(told(&lines), [""; 0]);
}

/// `RouterLines.tla`, `RoutersGoOn`: a hand-over that waited would never end here, as nobody reads.
#[test]
fn a_line_that_finds_no_room_or_nobody_or_is_too_long_is_dropped_at_once_and_told_of_once() {
    let data = TempDir::new("router-lines-dropped");
    let socket = agent(&data);
    let lines = hands_over(&data, || {
        tracing::warn!(error = "x".repeat(LARGEST_LINE), "too long");
        // Short enough, and twice as long once it is written as JSON.
        tracing::warn!(
            error = "\"".repeat(4_000),
            id = "\"".repeat(4_000),
            code = "\"".repeat(4_000),
            "too long"
        );
        (0..2_000).for_each(|n| tracing::info!(n, "a visitor's doing"));
    });
    let held = waits_in(&socket).len();
    assert!((1..2_000).contains(&held), "{held} lines found room");
    drop(socket);
    weft_testkit::heard_by(subscriber(lines.clone()), || tracing::info!("to nobody"));
    let why = format!(
        "{}: the agent had not read those before them; 1: no agent took them; 2: they were longer than 16 KB",
        2_000 - held
    );
    assert_eq!(told(&lines), [why]);
    assert_eq!(told(&lines), [""; 0], "once");
}

#[test]
fn what_was_dropped_is_told_of_once_a_minute_and_that_is_not_handed_over() {
    let data = TempDir::new("router-lines-told");
    let socket = agent(&data);
    let too_long = || tracing::warn!(error = "x".repeat(LARGEST_LINE), "too long");
    let lines = hands_over(&data, too_long);
    weft_testkit::heard_by(subscriber(lines.clone()), || lines.tell());
    assert_eq!(waits_in(&socket), [""; 0]);

    weft_testkit::heard_by(subscriber(lines.clone()), too_long);
    let telling = async {
        tokio::time::pause();
        let began = tokio::time::Instant::now();
        let lines = lines.clone();
        let three_times = TOLD_EVERY * 3 + Duration::from_secs(1);
        // ast-grep-ignore: test-limit-counts-a-halt -- on the clock paused above, which no halt moves.
        let _ran = tokio::time::timeout(three_times, lines.tell_of_dropped()).await;
        began.elapsed()
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let (_, told) = runtime.block_on(traced_through(telling));
    assert_eq!(told.len(), 1, "{told:?}");
}
