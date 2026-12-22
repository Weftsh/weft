//! The `UptimeStore` and `TellsOfUptime` contract: `weft_testkit::uptime_store_contract!(((store, activity), guard))`,
//! or `(async make(), run)`, the checks and the activity log of one store.

use std::time::Duration;

use weft_domain::{
    Activity, CHECK_MINUTE_MS, Check, Found, KEPT_OUTAGES, KEPT_UPTIME_CHECKS, Outage, ProjectId, Timestamp,
    UptimeChange, UptimeStatus,
};
use weft_ports::{ActivityStore, AlertStore, Mail, Recorded, TellsOfUptime, UptimeStore, Word};

use super::tells_of_servers::{confirmed, entry, said, word};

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

/// The change `check` makes, recorded with a word of it, `what`, when it makes one.
async fn record<U: TellsOfUptime<A>, A>(
    (store, log): &(U, A),
    project: &ProjectId,
    check: Check,
    what: &str,
) -> Option<UptimeChange> {
    let told = match store.record(log, project, &check, None).await.unwrap() {
        Recorded::Kept(change) => {
            assert_eq!(change, None, "a change is kept only with its word");
            return None;
        }
        Recorded::Untold { change, .. } => (change, word(check.at.as_millis(), what)),
    };
    let kept = store.record(log, project, &check, Some(&told)).await.unwrap();
    assert_eq!(kept, Recorded::Kept(Some(told.0.clone())));
    Some(told.0)
}

pub async fn claims_each_minute_once<U: UptimeStore, A>((store, _): &(U, A)) {
    let shop = project("prj_shop");
    assert!(store.claim(&shop, minute(1)).await.unwrap());
    assert!(!store.claim(&shop, minute(1)).await.unwrap(), "claimed already");
    assert!(store.claim(&shop, minute(2)).await.unwrap());
    assert!(store.claim(&project("prj_blog"), minute(1)).await.unwrap(), "each project has its own");
}

pub async fn reads_nothing_before_the_first_check<U: UptimeStore, A>((store, _): &(U, A)) {
    let shop = project("prj_shop");
    store.claim(&shop, minute(1)).await.unwrap();
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing, None);
    assert!(read.checks.is_empty(), "a minute claimed is no check");
    assert!(read.outages.is_empty());
}

pub async fn keeps_each_check_whole_and_reads_them_by_minute<U: TellsOfUptime<A>, A>(kept: &(U, A)) {
    let store = &kept.0;
    let shop = project("prj_shop");
    for check in [answered(2, 404), failed(3, "no answer within 10 seconds"), answered(1, 200)] {
        store.claim(&shop, check.minute).await.unwrap();
        record(kept, &shop, check, "changed").await;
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

/// Down once two checks in a row fail, up once one succeeds: each change told once, its outage kept.
pub async fn goes_down_and_up_once_each_and_keeps_the_outage<U, A>(kept: &(U, A))
where
    U: TellsOfUptime<A>,
    A: ActivityStore,
{
    let store = &kept.0;
    let shop = project("prj_shop");
    assert_eq!(record(kept, &shop, answered(1, 200), "changed").await, None);
    assert_eq!(record(kept, &shop, answered(2, 502), "changed").await, None, "one failure is not an outage");
    let down = record(kept, &shop, answered(3, 502), "down").await;
    assert_eq!(down, Some(UptimeChange::Down { since: at(2), at: at(3), reason: "502".to_owned() }));
    assert_eq!(record(kept, &shop, failed(4, "connection refused"), "changed").await, None, "told once");
    let open = store.read(&shop, 0).await.unwrap();
    assert_eq!(open.standing.as_ref().map(|s| (s.status, s.since)), Some((UptimeStatus::Down, at(2))));
    assert_eq!(open.outages, [Outage { started: at(2), ended: None, reason: "502".to_owned() }]);
    let up = record(kept, &shop, answered(5, 200), "up").await;
    let three_minutes = Duration::from_secs(180);
    assert_eq!(up, Some(UptimeChange::Up { at: at(5), down_for: three_minutes }));
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing.as_ref().map(|s| (s.status, s.since)), Some((UptimeStatus::Up, at(5))));
    assert_eq!(read.outages, [Outage { started: at(2), ended: Some(at(5)), reason: "502".to_owned() }]);
    assert_eq!(said(&kept.1).await, ["down", "up"]);
}

/// The check that changes the standing, the change and its word are kept all or none (`UptimeMC.must-fail-split.cfg`):
/// nothing is kept with no word, with one of another change, or with one that cannot be written, and the next check
/// that fails makes the change then.
pub async fn keeps_nothing_of_a_change_that_is_not_told<U, A>((store, log): &(U, A))
where
    U: TellsOfUptime<A>,
    A: ActivityStore + AlertStore,
{
    let shop = project("prj_shop");
    confirmed(log).await;
    for check in [answered(1, 200), answered(2, 502)] {
        assert_eq!(store.record(log, &shop, &check, None).await.unwrap(), Recorded::Kept(None));
    }
    let down = UptimeChange::Down { since: at(2), at: at(3), reason: "502".to_owned() };
    let untold = Recorded::Untold { change: down.clone(), ever_healthy: true };
    let entry = entry(at(3).as_millis(), "down");
    let unwritable = Activity { what: "\0".to_owned(), ..entry.clone() };
    let other = UptimeChange::Up { at: at(3), down_for: Duration::ZERO };
    assert_eq!(store.record(log, &shop, &answered(3, 502), None).await.unwrap(), untold);
    let another = (other, word(at(3).as_millis(), "up"));
    assert_eq!(store.record(log, &shop, &answered(3, 502), Some(&another)).await.unwrap(), untold);
    let lost = Word { entry: entry.clone(), mail: Mail::From { alert: unwritable, due: at(3) } };
    store.record(log, &shop, &answered(3, 502), Some(&(down, lost))).await.unwrap_err();
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.checks, [answered(1, 200), answered(2, 502)]);
    assert_eq!(read.standing.map(|s| s.status), Some(UptimeStatus::Up));
    assert!(read.outages.is_empty() && said(log).await.is_empty());

    let later = UptimeChange::Down { since: at(2), at: at(4), reason: "502".to_owned() };
    let told = (later.clone(), Word { entry, mail: Mail::None });
    let kept = store.record(log, &shop, &answered(4, 502), Some(&told)).await.unwrap();
    assert_eq!(kept, Recorded::Kept(Some(later)), "the next look tells it");
    assert_eq!(said(log).await, ["down"]);
}

/// A result that arrives after a newer one was applied is kept as a check and moves nothing
/// (`Uptime.tla`'s `FollowsTheNewest`).
pub async fn keeps_a_late_check_without_letting_it_move_the_standing<U: TellsOfUptime<A>, A>(kept: &(U, A)) {
    let store = &kept.0;
    let shop = project("prj_shop");
    record(kept, &shop, answered(3, 503), "changed").await;
    record(kept, &shop, answered(4, 503), "changed").await;
    assert_eq!(record(kept, &shop, answered(2, 200), "changed").await, None, "older than the newest applied");
    assert_eq!(
        record(kept, &shop, answered(4, 200), "changed").await,
        None,
        "no newer than the newest applied"
    );
    let read = store.read(&shop, 0).await.unwrap();
    assert_eq!(read.standing.map(|s| s.status), Some(UptimeStatus::Down));
    assert_eq!(read.checks.first(), Some(&answered(2, 200)), "kept all the same");
    assert_eq!(read.checks.last(), Some(&answered(4, 503)), "a minute keeps the first check recorded for it");
    assert_eq!(read.checks.len(), 3);
}

pub async fn keeps_projects_apart<U: TellsOfUptime<A>, A>(kept: &(U, A)) {
    let store = &kept.0;
    let (shop, blog) = (project("prj_shop"), project("prj_blog"));
    record(kept, &shop, answered(1, 500), "changed").await;
    record(kept, &blog, answered(2, 500), "changed").await;
    assert_eq!(store.read(&shop, 0).await.unwrap().checks, [answered(1, 500)]);
    assert_eq!(
        store.read(&blog, 0).await.unwrap().standing.map(|s| s.fails),
        Some(1),
        "blog's first failure"
    );
}

/// Checks a day, outages thirty days after they ended; an outage still open is kept however long it lasts.
pub async fn forgets_old_checks_and_outages_long_over<U: TellsOfUptime<A>, A>(kept: &(U, A)) {
    let store = &kept.0;
    let shop = project("prj_shop");
    let day = KEPT_UPTIME_CHECKS.as_secs() / 60;
    let month = KEPT_OUTAGES.as_secs() / 60;
    store.claim(&shop, minute(0)).await.unwrap();
    for check in [answered(0, 500), answered(1, 500), answered(2, 200), answered(3, 500), answered(4, 500)] {
        record(kept, &shop, check, "changed").await;
    }
    record(kept, &shop, answered(day + 1, 500), "changed").await;
    let read = store.read(&shop, 0).await.unwrap();
    let minutes: Vec<u64> = read.checks.iter().map(|c| c.minute).collect();
    assert_eq!(minutes, [minute(2), minute(3), minute(4), minute(day + 1)], "a day before the newest on");
    assert!(store.claim(&shop, minute(0)).await.unwrap(), "its claim forgotten with it");
    assert_eq!(read.outages.len(), 2, "the second is still open");
    record(kept, &shop, answered(month + 3, 500), "changed").await;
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
                keeps_nothing_of_a_change_that_is_not_told,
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
                keeps_nothing_of_a_change_that_is_not_told,
                keeps_a_late_check_without_letting_it_move_the_standing, keeps_projects_apart,
                forgets_old_checks_and_outages_long_over);
        }
    };
}
