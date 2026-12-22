use weft_adapter_fakes::MemoryJobs;
use weft_domain::{EnvTarget, JobKind, Lease, ProjectId, RepoRef, RevisionId};
use weft_testkit::{TracedEvent, block_on, traced};

use super::*;

const LEASE: Duration = Duration::from_secs(30);

fn build(id: &str, max_attempts: u32) -> Job {
    let kind = JobKind::Build {
        project: ProjectId::parse("prj_1").unwrap(),
        revision: RevisionId::parse("rev_1").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment: EnvTarget::Production,
        commit: None,
        root: None,
        pushed: false,
        again: None,
        ahead: false,
    };
    Job { id: JobId::parse(id).unwrap(), kind, lease: Lease::new(max_attempts, 10), created_at: at(0) }
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_1").unwrap()
}

fn s1() -> ServerId {
    ServerId::parse("srv_1").unwrap()
}

/// The lines about jobs, as (message, the job span's id), leaving the telemetry events out.
fn lines(events: &[TracedEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter(|event| event.target != telemetry::TARGET)
        .map(|event| {
            let id = event.span("job").and_then(|job| job.fields.get("id")).cloned().unwrap_or_default();
            (event.message().to_owned(), id)
        })
        .collect()
}

fn finished(events: &[TracedEvent]) -> Vec<&TracedEvent> {
    events.iter().filter(|event| event.target == telemetry::TARGET).collect()
}

fn field<'a>(event: &'a TracedEvent, name: &str) -> &'a str {
    event.fields.get(name).map_or("", String::as_str)
}

#[test]
fn traces_a_job_from_queued_to_succeeded_in_a_span_of_its_own() {
    let jobs = MemoryJobs::default();
    let queue = Traced(&jobs);
    let ((), events) = traced(|| {
        block_on(queue.enqueue(build("job_1", 3))).unwrap();
        block_on(queue.enqueue(build("job_2", 3))).unwrap();
        let claimed = block_on(queue.claim(&s1(), &[shop()], at(5), LEASE, &|_| true)).unwrap().unwrap();
        block_on(queue.finish(&claimed.id, &s1(), at(34), Ok(()))).unwrap();
    });
    let job = |message: &str| (message.to_owned(), "job_1".to_owned());
    assert_eq!(
        lines(&events),
        [job("queued"), job("already queued"), job("handed to the server"), job("succeeded")],
        "the same work queued again is the job queued first"
    );
    let span = events.first().and_then(|event| event.span("job")).unwrap();
    let fields: Vec<(&str, &str)> = span.fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(
        fields,
        [
            ("id", "job_1"),
            ("key", "build:rev_1"),
            ("kind", "build"),
            ("project", "prj_1"),
            ("revision", "rev_1")
        ]
    );
    let handed = events.iter().find(|event| event.message() == "handed to the server").unwrap();
    assert_eq!((field(handed, "server"), field(handed, "attempt")), ("srv_1", "1"));
    let [event] = finished(&events)[..] else { panic!("one telemetry event: {events:?}") };
    let said: Vec<(&str, &str)> = event.fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(
        said,
        [
            ("attempts", "1"),
            ("event", "job.finished"),
            ("kind", "build"),
            ("outcome", "succeeded"),
            ("project", "prj_1"),
            ("seconds", "34"),
        ]
    );
    assert_eq!(event.span("job").and_then(|job| job.fields.get("id")).map(String::as_str), Some("job_1"));
}

#[test]
fn says_why_a_job_failed_in_its_line_and_never_in_its_event() {
    let jobs = MemoryJobs::default();
    let queue = Traced(&jobs);
    let ((), events) = traced(|| {
        block_on(queue.enqueue(build("job_1", 3))).unwrap();
        block_on(queue.claim(&s1(), &[shop()], at(0), LEASE, &|_| true)).unwrap();
        let why = Err("npm run build exited with 1 in /srv/acme".to_owned());
        block_on(queue.finish(&JobId::parse("job_1").unwrap(), &s1(), at(9), why)).unwrap();
    });
    let failed = events.iter().find(|event| event.message() == "failed").unwrap();
    assert_eq!(
        (failed.level.as_str(), field(failed, "reason")),
        ("WARN", "npm run build exited with 1 in /srv/acme")
    );
    let [event] = finished(&events)[..] else { panic!("one telemetry event: {events:?}") };
    assert_eq!(field(event, "outcome"), "failed");
    assert!(event.fields.values().all(|value| !value.contains("npm")), "the team's own output stays theirs");
}

#[test]
fn tells_of_a_job_once_however_often_its_end_is_reported_or_looked_for() {
    let jobs = MemoryJobs::default();
    let queue = Traced(&jobs);
    let ((), events) = traced(|| {
        block_on(queue.enqueue(build("job_1", 1))).unwrap();
        block_on(queue.claim(&s1(), &[shop()], at(0), LEASE, &|_| true)).unwrap();
        assert_eq!(block_on(queue.expire(at(29))).unwrap(), Vec::new(), "its lease has a second to run");
        assert_eq!(block_on(queue.expire(at(30))).unwrap().len(), 1);
        assert_eq!(block_on(queue.expire(at(31))).unwrap(), Vec::new(), "expired already");
        let late = block_on(queue.finish(&JobId::parse("job_1").unwrap(), &s1(), at(32), Ok(())));
        assert!(late.is_err(), "a report once it has ended is refused");
    });
    let [event] = finished(&events)[..] else { panic!("one telemetry event: {events:?}") };
    assert_eq!((field(event, "outcome"), field(event, "seconds")), ("stopped_responding", "30"));
    let stopped = events.iter().find(|event| event.message() == "stopped_responding").unwrap();
    assert_eq!(stopped.level, "WARN");
}

#[test]
fn hands_out_nothing_and_says_nothing_when_no_job_waits() {
    let jobs = MemoryJobs::default();
    let (claimed, events) =
        traced(|| block_on(Traced(&jobs).claim(&s1(), &[shop()], at(0), LEASE, &|_| true)).unwrap());
    assert_eq!((claimed, events), (None, Vec::new()));
}
