use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use weft_contracts::RouterLoad;
use weft_domain::Answers;
use weft_testkit::TempDir;

use super::{Traffic, read, reported};

/// How far back the router below remembers: the real one's ten seconds, in short.
const REMEMBERS: Duration = Duration::from_secs(1);

fn write(load: &PathBuf, answered: u64) {
    let answers = Answers { answered, median_us: 2_162_000, busiest_replica: 7 };
    let answers = if answered == 0 { [].into() } else { [("prj_1/rev_2".to_owned(), answers)].into() };
    let report = RouterLoad { answers, ..RouterLoad::default() };
    // Whole or not at all, as the router writes it.
    let part = load.with_extension("part");
    std::fs::write(&part, serde_json::to_vec(&report).unwrap()).unwrap();
    std::fs::rename(&part, load).unwrap();
}

fn answered(report: &RouterLoad) -> u64 {
    report.answers.values().map(|answers| answers.answered).sum()
}

/// #1549: 40 requests were answered, another scenario's step held the task all of them are polled from, and by the next
/// look the router had forgotten every one: "the router reported {}".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_router_counted_is_still_there_after_another_step_held_the_scenarios_up() {
    let data = TempDir::new("features-traffic");
    let load = data.path().join("load.json");
    let given = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let (counted, written) = (Arc::clone(&given), load.clone());
    let router = tokio::spawn(async move {
        loop {
            let recent = counted.lock().unwrap().iter().filter(|at| at.elapsed() < REMEMBERS).count();
            write(&written, recent as u64);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let mut traffic = Traffic::keep(7, move |_| {
        given.lock().unwrap().push(Instant::now());
        async { (200, String::new()) }
    });
    reported(&load, Duration::from_secs(60), ("", &traffic), |report| {
        traffic.answered() >= 40 && answered(report) >= 10
    })
    .await;
    // As a step that blocks does: this thread runs nothing else, the runtime's others go on.
    std::thread::sleep(2 * REMEMBERS);
    let left = answered(&read(&load));
    assert!(left >= 10, "the agent's turn comes now, and reads {left} answers");
    assert!(traffic.end().await.len() >= 40);
    router.abort();
}

#[tokio::test(start_paused = true)]
async fn a_report_that_never_comes_fails_the_step_which_says_what_the_reports_held() {
    let data = TempDir::new("features-traffic-never");
    let load = data.path().join("load.json");
    write(&load, 9);
    let forgets = load.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(12)).await;
        write(&forgets, 0);
    });
    let waited = tokio::spawn(async move {
        let none = Traffic::keep(0, |_| async { (200, String::new()) });
        let sent = ("40 sent 7 at a time", &none);
        reported(&load, Duration::from_secs(60), sent, |report| answered(report) >= 10).await;
    });
    let failed = waited.await.unwrap_err().into_panic();
    let said = failed.downcast_ref::<String>().unwrap();
    let held = "40 sent 7 at a time, 0 answered {}; the router reported \
                [0.0 s: 9 answered, the middle one in 2162 ms, 7 at one replica][12.0 s: nothing]; the longest";
    assert!(said.starts_with(held), "{said}");
}

/// The review of #1553: with every request answered 502, the step failed with how many were answered and no word of it.
#[tokio::test(start_paused = true)]
async fn a_report_that_never_comes_fails_the_step_which_says_what_the_requests_were_answered() {
    let data = TempDir::new("features-traffic-502");
    let load = data.path().join("load.json");
    let asked = Arc::new(AtomicU64::new(0));
    let traffic = Traffic::keep(7, move |_| {
        let n = asked.fetch_add(1, Ordering::SeqCst);
        async move { if n < 40 { (502, "no replica".to_owned()) } else { std::future::pending().await } }
    });
    let waited = tokio::spawn(async move {
        let sent = ("40 or more sent 7 at a time", &traffic);
        reported(&load, Duration::from_secs(60), sent, |report| answered(report) >= 10).await;
    });
    let failed = waited.await.unwrap_err().into_panic();
    let said = failed.downcast_ref::<String>().unwrap();
    let held = "40 or more sent 7 at a time, 40 answered {502: 40}; the router reported [0.0 s: nothing]; the longest";
    assert!(said.starts_with(held), "{said}");
}

#[tokio::test]
async fn traffic_stops_with_its_scenario() {
    let sent = Arc::new(());
    let held = Arc::clone(&sent);
    let traffic = Traffic::keep(2, move |_| {
        let _ = &held;
        async { (200, String::new()) }
    });
    drop(traffic);
    let since = Instant::now();
    while Arc::strong_count(&sent) > 1 {
        assert!(since.elapsed() < Duration::from_secs(60), "its clients still send");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
