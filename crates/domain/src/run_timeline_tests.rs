use std::cell::Cell;

use proptest::prelude::*;

use super::*;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn event(step: &str, sub: Option<&str>, retry: Option<(&str, u32)>, done: bool, ms: u64) -> ProgressEvent {
    ProgressEvent {
        step: step.to_owned(),
        sub_status: sub.map(str::to_owned),
        retry: retry.map(|(reason, n)| (reason.to_owned(), n)),
        done,
        at: at(ms),
    }
}

#[test]
fn deploy_steps_map_in_order_from_events() {
    let events = [
        event("clone", None, None, false, 1_000),
        event("clone", None, None, true, 2_000),
        event("build", Some("Installing dependencies"), None, false, 3_000),
        event("build", None, None, true, 4_000),
        event("health", Some("Waiting on 3000"), None, false, 5_000),
        event("cutover", None, None, false, 6_000),
    ];
    let timeline = timeline_of(
        RunKind::Deploy,
        "Deploy main".into(),
        vec!["preview".into()],
        at(0),
        at(6_000),
        None,
        &events,
        None,
    );
    assert_eq!(timeline.steps.len(), 4);
    assert_eq!(timeline.steps[0].name, "Clone");
    assert_eq!(timeline.steps[0].state, StepState::Complete);
    assert_eq!(timeline.steps[1].state, StepState::Complete);
    assert_eq!(timeline.steps[2].state, StepState::Complete);
    assert_eq!(timeline.steps[3].state, StepState::Active);
    assert_eq!(timeline.current_index, 3);
    assert!(timeline.finished_at.is_none());
}

/// A deploy ends when visitors are switched over. The certificate is the router's, and may come later.
#[test]
fn a_deploys_steps_name_only_what_the_deploy_has_seen() {
    let terminal = Some(Ok(()));
    let timeline = timeline_of(RunKind::Deploy, "main".into(), vec![], at(0), at(1_000), terminal, &[], None);
    let steps: Vec<_> = timeline.steps.iter().map(|s| (s.id.as_str(), s.name.as_str(), s.state)).collect();
    assert_eq!(
        steps,
        [
            ("clone", "Clone", StepState::Complete),
            ("build", "Build", StepState::Complete),
            ("health", "Health check", StepState::Complete),
            ("cutover", "Cutover", StepState::Complete),
        ]
    );
}

#[test]
fn waiting_hint_activates_clone_before_events() {
    let timeline = timeline_of(
        RunKind::Deploy,
        "Deploy".into(),
        vec![],
        at(0),
        at(1_000),
        None,
        &[],
        Some("no server has room"),
    );
    assert_eq!(timeline.steps[0].state, StepState::Active);
    assert_eq!(timeline.steps[0].sub_status.as_deref(), Some("no server has room"));
    assert!(timeline.steps[1..].iter().all(|s| s.state == StepState::Pending));
}

#[test]
fn retry_collapses_to_retry_count_after_recovery() {
    let events = [
        event("health", Some("Waiting on /healthz"), Some(("connection refused", 1)), false, 1_000),
        event("health", Some("Waiting on /healthz"), Some(("connection refused", 2)), false, 2_000),
        event("health", None, None, true, 3_000),
        event("cutover", None, None, false, 4_000),
    ];
    let timeline =
        timeline_of(RunKind::Deploy, "Deploy".into(), vec![], at(0), at(4_000), None, &events, None);
    let health = &timeline.steps[2];
    assert_eq!(health.state, StepState::Complete);
    assert_eq!(health.retry_count, 2);
    assert!(health.retry.is_none());
    assert!(health.sub_status.is_none());
    assert_eq!(timeline.steps[3].state, StepState::Active);
}

#[test]
fn failed_terminal_marks_active_step() {
    let events =
        [event("clone", None, None, true, 1_000), event("build", Some("npm run build"), None, false, 2_000)];
    let timeline =
        timeline_of(RunKind::Deploy, "Deploy".into(), vec![], at(0), at(3_000), Some(Err(())), &events, None);
    assert_eq!(timeline.steps[0].state, StepState::Complete);
    assert_eq!(timeline.steps[1].state, StepState::Failed);
    assert_eq!(timeline.steps[2].state, StepState::Pending);
    assert_eq!(timeline.finished_at, Some(at(3_000)));
    assert_eq!(timeline.current_index, 1);
}

#[test]
fn success_terminal_completes_every_step() {
    let events = [event("cutover", None, None, true, 1_000)];
    let timeline =
        timeline_of(RunKind::Deploy, "Deploy".into(), vec![], at(0), at(2_000), Some(Ok(())), &events, None);
    assert!(timeline.steps.iter().all(|s| s.state == StepState::Complete));
    assert_eq!(timeline.finished_at, Some(at(2_000)));
}

#[test]
fn elapsed_words_formats_seconds_minutes_and_hours() {
    assert_eq!(elapsed_words(at(0), at(14_000)), "14s");
    assert_eq!(elapsed_words(at(0), at(65_000)), "1m 05s");
    assert_eq!(elapsed_words(at(0), at(7_383_000)), "2h 03m");
    assert_eq!(elapsed_words(at(1_000), at(1_000)), "0s");
}

#[test]
fn parse_progress_line_reads_markers() {
    let clone = parse_progress_line("weft:progress step=clone", at(1)).unwrap();
    assert_eq!(clone.step, "clone");
    assert!(!clone.done);
    assert!(clone.sub_status.is_none());

    let build = parse_progress_line("weft:progress step=build sub=Installing dependencies", at(2)).unwrap();
    assert_eq!(build.sub_status.as_deref(), Some("Installing dependencies"));

    let health = parse_progress_line(
        "weft:progress step=health sub=Waiting on /healthz retry=2 reason=connection refused",
        at(3),
    )
    .unwrap();
    assert_eq!(health.retry, Some(("connection refused".into(), 2)));
    assert_eq!(health.sub_status.as_deref(), Some("Waiting on /healthz"));

    let done = parse_progress_line("weft:progress step=health done", at(4)).unwrap();
    assert!(done.done);

    assert!(parse_progress_line("npm ERR! failed", at(5)).is_none());
    assert!(parse_progress_line("weft:progress", at(6)).is_none());
}

/// How many bytes reading `rest`'s fields took.
fn reads_of(rest: &str) -> usize {
    let reads = Cell::new(0);
    fields(rest, &|i| {
        reads.set(reads.get() + 1);
        rest.as_bytes().get(i).copied()
    });
    reads.get()
}

#[test]
fn a_line_of_spaces_is_read_a_few_times_not_once_for_each_space() {
    let line = format!("step=build sub={}x", " ".repeat(4070));
    let reads = reads_of(&line);
    assert!(reads <= 5 * line.len() + 10, "{reads} reads of {} bytes", line.len());
}

#[test]
fn a_value_keeps_the_spaces_inside_it_and_ends_before_the_next_field() {
    let read = |rest: &'static str| fields(rest, &|i| rest.as_bytes().get(i).copied());
    assert_eq!(
        read("step=build  sub=a   b c   retry=2 done"),
        [("step", "build"), ("sub", "a   b c"), ("retry", "2"), ("done", "")]
    );
    assert_eq!(read("noise step= sub=a  "), [("noise", ""), ("step", ""), ("sub", "a")]);
    assert_eq!(read("sub=a don x donee=1"), [("sub", "a don x"), ("donee", "1")]);
}

#[test]
fn a_line_longer_than_any_the_agent_writes_moves_nothing() {
    let start = "weft:progress step=health sub=Waiting on 3000 retry=2 reason=";
    let longest = format!("{start}{}", "n".repeat(MAX_PROGRESS_LINE - start.len()));
    assert_eq!(parse_progress_line(&longest, at(1)).unwrap().step, "health");
    assert!(parse_progress_line(&format!("{longest}n"), at(1)).is_none());
}

proptest! {
    #[test]
    fn fields_are_read_in_time_that_grows_with_the_line(rest in "([ \t]{0,40}|[a-c_=é]{0,8}|done|sub=){0,40}") {
        let reads = reads_of(&rest);
        prop_assert!(reads <= 5 * rest.len() + 10, "{reads} reads of {} bytes", rest.len());
    }
}

#[test]
fn provision_timeline_from_server_standing() {
    let creating =
        provision_timeline("srv_1".into(), vec![], "provisioning", false, false, at(0), at(1_000), &[]);
    assert_eq!(creating.steps[0].state, StepState::Active);
    assert_eq!(creating.steps[0].name, "Create server");
    assert_eq!(creating.steps[0].sub_status.as_deref(), Some("Waiting for the server"));

    let installing =
        provision_timeline("srv_1".into(), vec![], "provisioning", true, false, at(0), at(1_000), &[]);
    assert_eq!(installing.steps[0].state, StepState::Complete);
    assert_eq!(installing.steps[1].state, StepState::Active);
    assert_eq!((installing.steps.len(), installing.current_index), (4, 1));

    let edge = provision_timeline("srv_1".into(), vec![], "online", true, true, at(0), at(1_000), &[]);
    assert_eq!(edge.steps[2].state, StepState::Active);
    assert_eq!(edge.steps[2].name, "Connect edge");

    let ready = provision_timeline("srv_1".into(), vec![], "online", true, false, at(0), at(1_000), &[]);
    assert!(ready.steps.iter().all(|s| s.state == StepState::Complete));
    assert_eq!(ready.finished_at, Some(at(1_000)));

    let failed = provision_timeline("srv_1".into(), vec![], "offline", false, false, at(0), at(1_000), &[]);
    assert_eq!(failed.steps.iter().filter(|s| s.state == StepState::Failed).count(), 1);
}

#[test]
fn a_connected_servers_timeline_does_not_say_weft_created_it() {
    let names = |timeline: &RunTimeline| timeline.steps.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    let timeline = |events: &[ProgressEvent]| {
        provision_timeline("srv_1".into(), vec![], "not installed", false, false, at(0), at(1_000), events)
    };

    let coarse = timeline(&[]);
    assert_eq!(names(&coarse), ["Install runtime", "Connect edge", "Ready"]);
    assert_eq!((coarse.steps[0].state, coarse.current_index), (StepState::Active, 0));

    let edge = parse_progress_line("weft:progress step=edge", at(500)).unwrap();
    let from_events = timeline(&[edge]);
    assert_eq!(names(&from_events), names(&coarse));
    assert_eq!((from_events.steps[1].state, from_events.current_index), (StepState::Active, 1));
}

#[test]
fn deploy_timeline_from_status() {
    let waiting = deploy_timeline(
        "main".into(),
        vec!["production".into()],
        true,
        false,
        false,
        Some("no online server"),
        at(0),
        at(500),
    );
    assert_eq!(waiting.steps[0].sub_status.as_deref(), Some("no online server"));
    assert!(waiting.finished_at.is_none());

    let ready = deploy_timeline("main".into(), vec![], false, false, true, None, at(0), at(900));
    assert!(ready.steps.iter().all(|s| s.state == StepState::Complete));

    let failed = deploy_timeline("main".into(), vec![], false, true, false, None, at(0), at(900));
    assert!(failed.steps.iter().any(|s| s.state == StepState::Failed));
}
