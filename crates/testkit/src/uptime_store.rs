//! The `UptimeStore` contract: `weft_testkit::uptime_store_contract!((store, guard))`, or `(async make(), run)`.

use std::time::Duration;

use weft_domain::{
    CHECK_MINUTE_MS, Check, Found, KEPT_OUTAGES, KEPT_UPTIME_CHECKS, Outage, ProjectId, Timestamp,
    UptimeChange, UptimeStatus,
};
use weft_ports::UptimeStore;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

/// Some minute on 3 December 2026, as a count of minutes.
const TODAY: u64 = 29_413_440;

fn minute(n: u64) -> u64 {
    (TODAY + n) * CHECK_MINUTE_MS
}

fn at(n: u64) -> Timestamp {
    Timestamp::from_millis(minute(n) + 1_250)
}

/// A check in minute `TODAY + n` that found `status`.
pub fn answered(n: u64, status: u16) -> Check {
    Check { minute: minute(n), at: at(n), found: Found::Answered { status, took_ms: 40 + n } }
}

/// A check in minute `TODAY + n` that found no answer.
pub fn failed(n: u64, why: &str) -> Check {
    Check { minute: minute(n), at: at(n), found: Found::Failed { why: why.to_owned(), took_ms: 10_000 } }
}

pub async fn claims_each_minute_once(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    assert!(store.claim(&shop, minute(1)).await.unwrap());
    assert!(!store.claim(&shop, minute(1)).await.unwrap(), "claimed already");
    assert!(store.claim(&shop, minute(2)).await.unwrap());
    assert!(store.claim(&project("prj_blog"), minute(1)).await.unwrap(), "each project has its own");
}

pub async fn reads_nothing_before_the_first_check(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    store.claim(&shop, minute(1)).await.unwrap();
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing, None);
    assert!(read.checks.is_empty(), "a minute claimed is no check");
    assert!(read.outages.is_empty());
}

pub async fn keeps_each_check_whole_and_reads_them_by_minute(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    for check in [answered(2, 404), failed(3, "no answer within 10 seconds"), answered(1, 200)] {
        store.claim(&shop, check.minute).await.unwrap();
        store.record(&shop, check).await.unwrap();
    }
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.checks, [answered(1, 200), answered(2, 404), failed(3, "no answer within 10 seconds")]);
    let since = store.read(&shop, minute(2)).await.unwrap();
    assert_eq!(
        since.checks,
        [answered(2, 404), failed(3, "no answer within 10 seconds")],
        "from minute 2 on"
    );
}

/// Down once two checks in a row fail, up once one succeeds: each change returned once, its outage kept.
pub async fn goes_down_and_up_once_each_and_keeps_the_outage(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    assert_eq!(store.record(&shop, answered(1, 200)).await.unwrap(), None);
    assert_eq!(store.record(&shop, answered(2, 502)).await.unwrap(), None, "one failure is not an outage");
    let down = store.record(&shop, answered(3, 502)).await.unwrap();
    assert_eq!(down, Some(UptimeChange::Down { since: at(2), at: at(3), reason: "502".to_owned() }));
    assert_eq!(store.record(&shop, failed(4, "connection refused")).await.unwrap(), None, "told once");
    let open = store.read(&shop, 0).await.unwrap();
    assert_eq!(open.standing.as_ref().map(|s| (s.status, s.since)), Some((UptimeStatus::Down, at(2))));
    assert_eq!(open.outages, [Outage { started: at(2), ended: None, reason: "502".to_owned() }]);
    let up = store.record(&shop, answered(5, 200)).await.unwrap();
    let three_minutes = Duration::from_secs(180);
    assert_eq!(up, Some(UptimeChange::Up { at: at(5), down_for: three_minutes }));
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing.as_ref().map(|s| (s.status, s.since)), Some((UptimeStatus::Up, at(5))));
    assert_eq!(read.outages, [Outage { started: at(2), ended: Some(at(5)), reason: "502".to_owned() }]);
}

/// A result that arrives after a newer one was applied is kept as a check and moves nothing
/// (`Uptime.tla`'s `FollowsTheNewest`).
pub async fn keeps_a_late_check_without_letting_it_move_the_standing(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    store.record(&shop, answered(3, 503)).await.unwrap();
    store.record(&shop, answered(4, 503)).await.unwrap();
    assert_eq!(store.record(&shop, answered(2, 200)).await.unwrap(), None, "older than the newest applied");
    assert_eq!(
        store.record(&shop, answered(4, 200)).await.unwrap(),
        None,
        "no newer than the newest applied"
    );
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing.map(|s| s.status), Some(UptimeStatus::Down));
    assert_eq!(read.checks.first(), Some(&answered(2, 200)), "kept all the same");
    assert_eq!(read.checks.last(), Some(&answered(4, 503)), "a minute keeps the first check recorded for it");
    assert_eq!(read.checks.len(), 3);
}

pub async fn keeps_projects_apart(store: &impl UptimeStore) {
    let (shop, blog) = (project("prj_shop"), project("prj_blog"));
    store.record(&shop, answered(1, 500)).await.unwrap();
    store.record(&blog, answered(2, 500)).await.unwrap();
    assert_eq!(store.read(&shop, 0).await.unwrap().checks, [answered(1, 500)]);
    assert_eq!(
        store.read(&blog, 0).await.unwrap().standing.map(|s| s.fails),
        Some(1),
        "blog's first failure"
    );
}

/// Checks a day, outages thirty days after they ended; an outage still open is kept however long it lasts.
pub async fn forgets_old_checks_and_outages_long_over(store: &impl UptimeStore) {
    let shop = project("prj_shop");
    let day = KEPT_UPTIME_CHECKS.as_secs() / 60;
    let month = KEPT_OUTAGES.as_secs() / 60;
    store.claim(&shop, minute(0)).await.unwrap();
    for check in [answered(0, 500), answered(1, 500), answered(2, 200), answered(3, 500), answered(4, 500)] {
        store.record(&shop, check).await.unwrap();
    }
    store.record(&shop, answered(day + 1, 500)).await.unwrap();
    let read = store.read(&shop, 0).await.unwrap();
    let minutes: Vec<u64> = read.checks.iter().map(|c| c.minute).collect();
    assert_eq!(minutes, [minute(2), minute(3), minute(4), minute(day + 1)], "a day before the newest on");
    assert!(store.claim(&shop, minute(0)).await.unwrap(), "its claim forgotten with it");
    assert_eq!(read.outages.len(), 2, "the second is still open");
    store.record(&shop, answered(month + 3, 500)).await.unwrap();
    let outages = store.read(&shop, 0).await.unwrap().outages;
    assert_eq!(outages.len(), 1, "the first ended more than thirty days ago");
    assert_eq!(outages[0].started, at(3));
}

#[macro_export]
macro_rules! uptime_store_contract {
    (async $make:expr, $run:path) => {
        mod uptime_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(uptime_store; async $make, $run;
                claims_each_minute_once, reads_nothing_before_the_first_check,
                keeps_each_check_whole_and_reads_them_by_minute, goes_down_and_up_once_each_and_keeps_the_outage,
                keeps_a_late_check_without_letting_it_move_the_standing, keeps_projects_apart,
                forgets_old_checks_and_outages_long_over);
        }
    };
    ($make:expr) => {
        mod uptime_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(uptime_store; sync $make;
                claims_each_minute_once, reads_nothing_before_the_first_check,
                keeps_each_check_whole_and_reads_them_by_minute, goes_down_and_up_once_each_and_keeps_the_outage,
                keeps_a_late_check_without_letting_it_move_the_standing, keeps_projects_apart,
                forgets_old_checks_and_outages_long_over);
        }
    };
}
