use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::RouterMinute;
use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessSpec, Runtime, Usage};
use weft_testkit::TempDir;

use super::*;

/// 14:00 on some day, in milliseconds.
const TWO: u64 = 29_413_440 * MINUTE_MS;

struct Server {
    apps: Apps,
    runtime: Arc<MemoryRuntime>,
    clock: Arc<ManualClock>,
    _data: TempDir,
}

fn server() -> Server {
    let data = TempDir::new("agent-minutes");
    let runtime = Arc::new(MemoryRuntime::default());
    let clock = Arc::new(ManualClock::at(TWO + 1_000));
    let apps = Apps::new(
        data.path().to_path_buf(),
        Box::new(Arc::clone(&runtime)),
        Duration::from_secs(5),
        Box::new(Arc::clone(&clock)),
    );
    Server { apps, runtime, clock, _data: data }
}

fn run(server: &Server, id: &str, cpu_ms: u64, memory_mb: u64) {
    let spec = ProcessSpec {
        id: id.to_owned(),
        command: "serve".to_owned(),
        build: "/builds".into(),
        dir: "/builds".into(),
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    };
    server.runtime.start(&spec).unwrap();
    server.runtime.set_usage(id, Usage { cpu_ms, memory_mb });
}

/// A load report of `requests` for `prj_1/rev_1` in the minute starting at `minute`.
fn counted(minute: u64, requests: u64) -> RouterLoad {
    let totals =
        MinuteTotals { requests, ok: requests, p50_us: 900, p95_us: 4_000, ..MinuteTotals::default() };
    RouterLoad {
        minutes: vec![RouterMinute { app: "prj_1/rev_1".to_owned(), minute, totals }],
        ..RouterLoad::default()
    }
}

/// An app, its minute after 14:00, its requests, CPU and memory.
type Seen = (String, u64, u64, Option<u64>, Option<u64>);

fn seen(minutes: &[AgentMinute]) -> Vec<Seen> {
    minutes
        .iter()
        .map(|m| {
            (
                format!("{}/{}", m.project, m.revision),
                m.minute - TWO,
                m.totals.requests,
                m.totals.cpu_ms,
                m.totals.memory_mb,
            )
        })
        .collect()
}

#[test]
fn joins_the_routers_counts_with_what_each_apps_processes_used() {
    let server = server();
    run(&server, "prj_1.rev_1.web", 1_000, 40);
    run(&server, "prj_1.rev_1.web-2", 2_000, 30);
    run(&server, "prj_1.rev_1.worker", 500, 10);
    run(&server, "prj_2.rev_9.web", 0, 25);
    let first = server.apps.minutes_to_send(Some(&counted(TWO, 3)));
    assert_eq!(
        seen(&first),
        [
            ("prj_1/rev_1".to_owned(), 0, 3, Some(0), Some(80)),
            ("prj_2/rev_9".to_owned(), 0, 0, Some(0), Some(25))
        ],
        "CPU is counted from the first look on; memory is every process's at once"
    );
    server.runtime.set_usage("prj_1.rev_1.web", Usage { cpu_ms: 1_300, memory_mb: 20 });
    server.runtime.set_usage("prj_1.rev_1.worker", Usage { cpu_ms: 700, memory_mb: 10 });
    let second = server.apps.minutes_to_send(Some(&counted(TWO, 5)));
    assert_eq!(
        seen(&second)[0],
        ("prj_1/rev_1".to_owned(), 0, 5, Some(500), Some(80)),
        "the most memory held"
    );
}

#[test]
fn sends_the_process_nearest_its_own_limit_without_its_file_cache() {
    let server = server();
    let limit = AppLimits::for_environment(EnvTarget::Preview).memory_mb;
    run(&server, "prj_1.rev_1.web", 0, 240);
    run(&server, "prj_1.rev_1.web-2", 0, 30);
    run(&server, "prj_2.rev_9.web", 0, 25);
    let held = |id: &str, used_mb, memory_mb| {
        server.runtime.set_used_mb(id, used_mb);
        server
            .runtime
            .limit(id, AppLimits { memory_mb, ..AppLimits::for_environment(EnvTarget::Preview) })
            .unwrap();
    };
    let fullest = || {
        let sent = server.apps.minutes_to_send(Some(&RouterLoad::default()));
        assert_eq!(
            sent[0].totals.memory_mb,
            Some(270),
            "what they held together, its file cache too, as before"
        );
        sent.iter().map(|m| m.totals.fullest.map(|f| (f.used_mb, f.limit_mb))).collect::<Vec<_>>()
    };
    held("prj_1.rev_1.web", 60, 512);
    held("prj_1.rev_1.web-2", 50, limit);
    held("prj_2.rev_9.web", 9, limit);
    assert_eq!(fullest(), [Some((50, limit)), Some((9, limit))], "not the one that holds the most");
    held("prj_1.rev_1.web-2", 10, limit);
    assert_eq!(fullest()[0], Some((50, limit)), "the fullest it was in the minute");
    held("prj_1.rev_1.web", 500, 512);
    assert_eq!(fullest()[0], Some((500, 512)));
}

#[test]
fn sends_a_minute_again_only_when_it_changed() {
    let server = server();
    run(&server, "prj_1.rev_1.web", 1_000, 40);
    let load = counted(TWO, 3);
    let first = server.apps.minutes_to_send(Some(&load));
    server.apps.minutes_sent(&first);
    assert!(server.apps.minutes_to_send(Some(&load)).is_empty(), "nothing changed");
    let more = counted(TWO, 4);
    let next = server.apps.minutes_to_send(Some(&more));
    assert_eq!(seen(&next), [("prj_1/rev_1".to_owned(), 0, 4, Some(0), Some(40))]);
    assert_eq!(server.apps.minutes_to_send(Some(&more)).len(), 1, "not taken, so sent again");
}

#[test]
fn sends_nothing_without_the_routers_report_and_keeps_counting_what_apps_use() {
    let server = server();
    run(&server, "prj_1.rev_1.web", 1_000, 40);
    assert!(server.apps.minutes_to_send(None).is_empty());
    server.runtime.set_usage("prj_1.rev_1.web", Usage { cpu_ms: 1_250, memory_mb: 40 });
    assert!(server.apps.minutes_to_send(None).is_empty());
    let sent = server.apps.minutes_to_send(Some(&RouterLoad::default()));
    assert_eq!(seen(&sent), [("prj_1/rev_1".to_owned(), 0, 0, Some(250), Some(40))]);
}

#[test]
fn counts_a_process_started_again_from_nothing_and_forgets_minutes_older_than_five() {
    let server = server();
    run(&server, "prj_1.rev_1.web", 1_000, 40);
    server.apps.minutes_to_send(Some(&RouterLoad::default()));
    server.clock.advance(Duration::from_secs(60));
    server.runtime.set_usage("prj_1.rev_1.web", Usage { cpu_ms: 200, memory_mb: 40 });
    let restarted = server.apps.minutes_to_send(Some(&RouterLoad::default()));
    assert_eq!(seen(&restarted)[1], ("prj_1/rev_1".to_owned(), MINUTE_MS, 0, Some(200), Some(40)));
    server.clock.advance(Duration::from_secs(5 * 60));
    let later = server.apps.minutes_to_send(Some(&counted(TWO, 3)));
    assert!(later.iter().all(|m| m.minute > TWO + MINUTE_MS), "{:?}", seen(&later));
}
