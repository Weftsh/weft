//! Reports of what apps wrote to disk, kept at the same moment: real concurrency, which the fake cannot show
//! (`specs/tla/DiskReports.tla`: `NeverBothWait`, `Whole`).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Barrier;
use weft_domain::{DiskWrites, ProjectId};
use weft_ports::DiskWriteStore;
use weft_testkit::time_that_ran::Limit;

use super::{PgStores, fresh, run};

type Report = Vec<(ProjectId, String, DiskWrites)>;

/// A report of fifty projects' `rev_1`: nothing written by those `gone` says, and `files` files by the others.
fn report(files: u64, gone: fn(u64) -> bool) -> Report {
    let measure = |n| {
        let mut writes = DiskWrites::default();
        (0..if gone(n) { 0 } else { files }).for_each(|_| writes.count(&["data", "file"], 10));
        (ProjectId::parse(&format!("prj_{n:02}")).unwrap(), "rev_1".to_owned(), writes)
    };
    (0..50).map(measure).collect()
}

fn reversed(report: &Report) -> Report {
    report.iter().rev().cloned().collect()
}

/// Sends every report in the same moment, each from its server. A deadlock ends one with an error.
async fn at_once(stores: &PgStores, reports: [(&'static str, Report); 2]) {
    let together = Arc::new(Barrier::new(reports.len()));
    let sent = reports.map(|(server, report)| {
        let (stores, together) = (stores.clone(), Arc::clone(&together));
        tokio::spawn(async move {
            together.wait().await;
            stores.record_all(server, report, 1).await
        })
    });
    for one in sent {
        let kept = Limit::of(Duration::from_secs(30)).wait_for(one).await.expect("neither waits for ever");
        assert_eq!(kept.unwrap(), Ok(()));
    }
}

/// How many files the fifty projects are said to have written, in the order of their names.
async fn files(stores: &PgStores) -> Vec<u64> {
    let mut read = Vec::new();
    for (project, ..) in report(0, |_| false) {
        read.push(stores.read(&project, 0).await.unwrap().get("rev_1").map_or(0, |writes| writes.files));
    }
    read
}

#[test]
fn two_servers_that_report_the_same_projects_at_once_are_both_kept_whole() {
    run(async {
        let (stores, ()) = fresh().await;
        for round in 1..=20 {
            let (one, other) = (report(round, |_| false), report(100, |_| false));
            at_once(&stores, [("srv_a", one), ("srv_b", reversed(&other))]).await;
            assert_eq!(files(&stores).await, [round + 100; 50], "round {round}");
        }
    });
}

#[test]
fn one_server_that_sends_its_report_twice_at_once_has_it_kept_whole() {
    run(async {
        let (stores, ()) = fresh().await;
        for round in 1..=20 {
            // Of every other report all is kept, so that its rows are first held as they are written.
            let gone: fn(u64) -> bool = if round % 2 == 0 { |n| n % 2 == 0 } else { |_| false };
            let sent = report(round, gone);
            stores.record_all("srv_a", report(100, |_| false), 1).await.unwrap();
            at_once(&stores, [("srv_a", sent.clone()), ("srv_a", reversed(&sent))]).await;
            let whole: Vec<u64> = (0..50).map(|n| if gone(n) { 0 } else { round }).collect();
            assert_eq!(files(&stores).await, whole, "round {round}");
        }
    });
}

/// What one takes back the other keeps, so that each holds rows the other goes on to.
#[test]
fn of_two_different_reports_of_one_server_at_once_one_is_kept_whole() {
    run(async {
        let (stores, ()) = fresh().await;
        for round in 1..=20 {
            stores.record_all("srv_a", report(100, |_| false), 1).await.unwrap();
            let (one, other) = (report(1, |n| n % 2 == 0), report(2, |n| n % 2 == 1));
            at_once(&stores, [("srv_a", one), ("srv_a", reversed(&other))]).await;
            let whole = [[0, 1].repeat(25), [2, 0].repeat(25)];
            let read = files(&stores).await;
            assert!(whole.contains(&read), "round {round}: {read:?}");
        }
    });
}

/// A closed pool gives no connection, so what is answered without an error asked for none.
#[test]
fn a_report_with_nothing_to_keep_opens_no_transaction() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.pool.pool().close().await;
        assert_eq!(stores.record_all("srv_a", Vec::new(), 1).await, Ok(()));
        assert!(stores.record_all("srv_a", report(1, |_| false), 1).await.is_err());
    });
}
