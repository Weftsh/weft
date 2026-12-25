//! Uptime checks kept by the one statement (`uptime_unchanged.rs`) beside the transaction that keeps the rest: the same
//! rule in both, and neither undoes the other (`specs/tla/Uptime.tla`, `UptimeMC.must-fail-unordered.cfg`).

use std::time::Duration;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use sqlx::{Postgres, Transaction};
use tokio::task::JoinHandle;
use weft_domain::{CHECK_MINUTE_MS, Check, Found, ProjectId, Timestamp, UptimeStanding, UptimeStatus};
use weft_ports::{Recorded, TellsOfUptime, UptimeStore};
use weft_testkit::tells_of_servers::word;
use weft_testkit::uptime_store::answered;

use crate::project_deletion::BY_ID;
use crate::tests::{fresh, run};
use crate::{PgStores, millis, uptime, uptime_unchanged};

/// Far longer than any wait here takes, also on a busy machine.
const FOR_EVER: Duration = Duration::from_secs(30);

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

/// Records `check` of `prj_shop` as `Uptime::check` does, a change it makes told and then kept, on a task of its own.
fn records(stores: &PgStores, check: Check) -> JoinHandle<Recorded> {
    let (stores, shop) = (stores.clone(), project("prj_shop"));
    tokio::spawn(async move {
        match stores.record(&stores, &shop, &check, None).await.unwrap() {
            Recorded::Untold { change, .. } => {
                let told = (change, word(check.at.as_millis(), "changed"));
                stores.record(&stores, &shop, &check, Some(&told)).await.unwrap()
            }
            kept @ Recorded::Kept(_) => kept,
        }
    })
}

async fn done<T>(task: JoinHandle<T>) -> T {
    tokio::time::timeout(FOR_EVER, task).await.expect("nothing waits for ever").unwrap()
}

/// Returns once `task` is done or, with it, `waiting` statements on this test's own database wait for a row.
async fn done_or_waiting<T>(stores: &PgStores, task: &JoinHandle<T>, waiting: i64) {
    let count = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                 AND wait_event_type = 'Lock'";
    let waited = async {
        while !task.is_finished()
            && sqlx::query_scalar::<_, i64>(count).fetch_one(&stores.pool).await.unwrap() < waiting
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(FOR_EVER, waited).await.expect("it ends, or waits");
}

/// Holds the row of the claimed minute of `check`, which whoever keeps it has to write.
async fn hold_claim(stores: &PgStores, check: &Check) -> Transaction<'static, Postgres> {
    assert!(stores.claim(&project("prj_shop"), check.minute).await.unwrap());
    let mut held = stores.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM uptime_checks WHERE project = 'prj_shop' AND minute = $1 FOR UPDATE")
        .bind(uptime::signed(check.minute))
        .execute(&mut *held)
        .await
        .unwrap();
    held
}

/// Production up, with a first failure in minute 2: one more takes it down.
async fn failed_once() -> PgStores {
    let (stores, ()) = fresh().await;
    for check in [answered(1, 200), answered(2, 502)] {
        assert_eq!(done(records(&stores, check)).await, Recorded::Kept(None));
    }
    stores
}

async fn up_since_minute_4(stores: &PgStores) {
    let UptimeStanding { status, fails, last_minute, .. } =
        stores.read(&project("prj_shop"), 0).await.unwrap().standing.unwrap();
    assert_eq!((status, fails, last_minute), (UptimeStatus::Up, 0, answered(4, 200).minute));
}

/// `Apply` is one step in the model. Here the failed check of minute 3 is held between its read of the standing and its
/// write, by an outage that opens beside its own, as the good one of minute 4 arrives.
#[test]
fn a_newer_check_is_applied_after_an_older_one_that_has_read_the_standing() {
    run(async {
        let stores = failed_once().await;
        let mut held = stores.pool.begin().await.unwrap();
        sqlx::query("INSERT INTO uptime_outages (project, started, reason) VALUES ('prj_shop', $1, 'held')")
            .bind(millis(answered(2, 502).at))
            .execute(&mut *held)
            .await
            .unwrap();
        let older = records(&stores, answered(3, 502));
        done_or_waiting(&stores, &older, 1).await;
        let newer = records(&stores, answered(4, 200));
        done_or_waiting(&stores, &newer, 2).await;
        held.rollback().await.unwrap();
        assert!(matches!(done(older).await, Recorded::Kept(Some(_))), "minute 3 took it down");
        let up = done(newer).await;
        up_since_minute_4(&stores).await;
        assert!(matches!(up, Recorded::Kept(Some(_))), "minute 4 found it up again");
    });
}

/// The other way round: the good check of minute 4 has moved the standing and not committed as the failed one of
/// minute 3 comes to read it.
#[test]
fn an_older_check_moves_nothing_once_a_newer_one_has_moved_the_standing() {
    run(async {
        let stores = failed_once().await;
        let held = hold_claim(&stores, &answered(4, 200)).await;
        let newer = records(&stores, answered(4, 200));
        done_or_waiting(&stores, &newer, 1).await;
        let older = records(&stores, answered(3, 502));
        done_or_waiting(&stores, &older, 2).await;
        held.rollback().await.unwrap();
        assert_eq!(done(newer).await, Recorded::Kept(None));
        let late = done(older).await;
        up_since_minute_4(&stores).await;
        assert_eq!(late, Recorded::Kept(None));
        let read = stores.read(&project("prj_shop"), 0).await.unwrap();
        assert!(read.checks.contains(&answered(3, 502)), "kept all the same");
        assert!(read.outages.is_empty());
    });
}

/// A deletion takes the project's standing before its checks, as keeping a check does, so neither waits for what the
/// other holds. Here a check comes once the deletion has taken the checks.
#[test]
fn a_projects_deletion_and_a_check_of_it_never_wait_for_each_other() {
    run(async {
        let stores = failed_once().await;
        assert!(stores.claim(&project("prj_shop"), answered(3, 200).minute).await.unwrap());
        let mut deletion = stores.pool.begin().await.unwrap();
        let checks_taken = BY_ID.iter().position(|sql| sql.contains("uptime_checks")).unwrap();
        let (first, rest) = BY_ID.split_at(checks_taken + 1);
        for statement in first {
            sqlx::query(*statement).bind(["prj_shop"]).execute(&mut *deletion).await.unwrap();
        }
        let check = records(&stores, answered(3, 200));
        done_or_waiting(&stores, &check, 1).await;
        for statement in rest {
            sqlx::query(*statement).bind(["prj_shop"]).execute(&mut *deletion).await.unwrap();
        }
        deletion.commit().await.unwrap();
        assert_eq!(done(check).await, Recorded::Kept(None));
    });
}

/// Checks by how many minutes after the one before they are, a few of them late, a day or a month on.
fn checks() -> impl Strategy<Value = Vec<Check>> {
    const DAY: i64 = 24 * 60;
    let gap = prop_oneof![12 => 1..3_i64, 1 => -2..1_i64, 1 => DAY - 2..DAY + 3, 1 => 30 * DAY..31 * DAY];
    let took = 0..10_000_u64;
    let found = prop_oneof![
        3 => (200..600_u16, took.clone()).prop_map(|(status, took_ms)| Found::Answered { status, took_ms }),
        2 => took.prop_map(|took_ms| Found::Failed { why: "connection refused".to_owned(), took_ms }),
    ];
    prop::collection::vec((gap, 0..CHECK_MINUTE_MS, found), 1..16).prop_map(|made| {
        let mut newest = 29_413_440;
        let check = |(gap, after, found): (i64, u64, Found)| {
            let n = u64::try_from(newest + gap).unwrap();
            newest = newest.max(newest + gap);
            let minute = n * CHECK_MINUTE_MS;
            Check { minute, at: Timestamp::from_millis(minute + after), found }
        };
        made.into_iter().map(check).collect()
    })
}

/// Keeps `check` by the transaction alone, a change it makes told.
async fn in_transaction(stores: &PgStores, project: &ProjectId, check: &Check) {
    if let Recorded::Untold { change, .. } = stores.keep_in_transaction(project, check, None).await.unwrap() {
        let told = (change, word(check.at.as_millis(), "changed"));
        stores.keep_in_transaction(project, check, Some(&told)).await.unwrap();
    }
}

/// One project's checks go through the statement where it takes them, another's through the transaction alone.
#[test]
fn the_statement_leaves_what_the_rule_says_and_what_the_transaction_does() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (stores, ()) = runtime.block_on(fresh());
    let compared = async |checks: Vec<Check>| {
        let id = weft_testkit::real::random_hex(8);
        let (one, other) = (project(&format!("prj_{id}")), project(&format!("prj_{id}_other")));
        for check in &checks {
            let before = stores.read(&one, 0).await.unwrap();
            let applied = UptimeStanding::apply(before.standing.as_ref(), check);
            let fits = before.standing.is_some() && applied.as_ref().is_some_and(|a| a.change.is_none());
            let kept = uptime_unchanged::keep(&stores.pool, &one, check).await.unwrap();
            prop_assert_eq!(kept, fits, "{:?} after {:?}", check, before.standing);
            if !kept {
                prop_assert_eq!(stores.read(&one, 0).await.unwrap(), before, "it wrote nothing");
                in_transaction(&stores, &one, check).await;
            }
            in_transaction(&stores, &other, check).await;
            let after = stores.read(&one, 0).await.unwrap();
            prop_assert_eq!(&after, &stores.read(&other, 0).await.unwrap());
            if let Some(applied) = applied {
                prop_assert_eq!(after.standing, Some(applied.standing));
            }
        }
        Ok(())
    };
    let config = Config { cases: 100, failure_persistence: None, ..Config::default() };
    TestRunner::new(config).run(&checks(), |checks| runtime.block_on(compared(checks))).unwrap();
}
