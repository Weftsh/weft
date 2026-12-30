//! Reports of many projects' minutes on a real Postgres: whole or not at all, and never in each other's way
//! (`specs/tla/MinuteReports.tla`).

use std::time::Duration;

use weft_domain::{ProjectId, Timestamp};
use weft_ports::{KEPT_METRIC_MINUTES, MINUTE_MS, MetricRow, MetricStore, MetricStoreError};
use weft_testkit::metric_store::row;
use weft_testkit::time_that_ran::Limit;

use super::{fresh, reconnect, run};
use crate::PgStores;

type Report = Vec<(ProjectId, MetricRow)>;

/// Some seconds into the minute `minute` of the contract's rows.
fn at(minute: u64) -> Timestamp {
    Timestamp::from_millis(row("", "", minute, 0).minute + 17_250)
}

/// `server`'s report of `minute` for fifty projects.
fn report(server: &str, minute: u64, requests: u64) -> Report {
    let project = |n| ProjectId::parse(&format!("prj_{n:02}")).unwrap();
    (0..50).map(|n| (project(n), row("rev_1", server, minute, requests))).collect()
}

fn reversed(mut report: Report) -> Report {
    report.reverse();
    report
}

async fn all(stores: &PgStores) -> Report {
    let projects: Vec<ProjectId> = report("", 0, 0).into_iter().map(|(project, _)| project).collect();
    stores.read_projects(&projects, 0).await.unwrap()
}

/// Has Postgres run `body` before it does `before` to a row of `table`: to be slow there, or to fail.
pub(super) async fn on_each_row(
    stores: &PgStores,
    table: &'static str,
    before: &'static str,
    body: &'static str,
) {
    let function = format!(
        "CREATE OR REPLACE FUNCTION each_row() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN {body}; RETURN COALESCE(NEW, OLD); END $$"
    );
    let trigger = format!(
        "CREATE TRIGGER each_row BEFORE {before} ON {table} FOR EACH ROW EXECUTE FUNCTION each_row()"
    );
    for statement in [function, trigger] {
        // nosemgrep: sql-built-at-run-time -- made of this file's own words
        sqlx::query(sqlx::AssertSqlSafe(statement)).execute(&stores.pool).await.unwrap();
    }
}

/// Two reports at the same moment, through two control planes, each row of which takes a millisecond: both are kept.
async fn at_once(stores: &PgStores, one: Report, other: Report, now: Timestamp) {
    on_each_row(stores, "metric_minutes", "INSERT OR DELETE", "PERFORM pg_sleep(0.001)").await;
    let beside = reconnect(stores).await;
    let both = tokio::join!(stores.record_projects(one, now), beside.record_projects(other, now));
    assert_eq!(both, (Ok(()), Ok(())));
}

#[test]
fn two_servers_that_report_the_same_projects_at_once_are_both_kept_whole() {
    run(async {
        let (stores, ()) = fresh().await;
        for server in ["srv_a", "srv_b"] {
            stores.record_projects(report(server, 0, 1), at(0)).await.unwrap();
        }
        let day = KEPT_METRIC_MINUTES + 1;
        let (one, other) = (report("srv_a", day, 2), report("srv_b", day, 3));
        at_once(&stores, one.clone(), reversed(other.clone()), at(day)).await;
        let expected: Report = one.into_iter().zip(other).flat_map(|(a, b)| [a, b]).collect();
        assert_eq!(all(&stores).await, expected, "each server's, and none of the old");
    });
}

#[test]
fn a_report_sent_twice_at_once_is_kept_whole() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.record_projects(report("srv_a", 0, 1), at(0)).await.unwrap();
        let day = KEPT_METRIC_MINUTES + 1;
        let sent = report("srv_a", day, 2);
        at_once(&stores, sent.clone(), reversed(sent.clone()), at(day)).await;
        assert_eq!(all(&stores).await, sent);
    });
}

#[test]
fn an_old_minute_another_report_is_forgetting_is_left_to_it() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.record_projects(report("srv_a", 0, 1), at(0)).await.unwrap();
        let mut other = stores.pool.begin().await.unwrap();
        let locks = "SELECT 1 FROM metric_minutes WHERE project = 'prj_07' FOR UPDATE";
        sqlx::query(locks).execute(&mut *other).await.unwrap();
        let day = KEPT_METRIC_MINUTES + 1;
        let kept = stores.record_projects(report("srv_a", day, 2), at(day));
        Limit::of(Duration::from_secs(10)).wait_for(kept).await.expect("it waited for the other").unwrap();
        let old =
            |rows: Report| rows.iter().filter(|(_, r)| r.minute < at(day).as_millis() - MINUTE_MS).count();
        assert_eq!(old(all(&stores).await), 1, "the one that is held");
        other.rollback().await.unwrap();
        stores.record_projects(report("srv_a", day, 3), at(day)).await.unwrap();
        assert_eq!(old(all(&stores).await), 0, "the next report finds what is left");
    });
}

#[test]
fn a_report_that_fails_half_way_keeps_nothing_and_forgets_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        let before = report("srv_a", 0, 1);
        stores.record_projects(before.clone(), at(0)).await.unwrap();
        let fails = "IF OLD.project = 'prj_30' THEN RAISE EXCEPTION 'the disk is full'; END IF";
        on_each_row(&stores, "metric_minutes", "DELETE", fails).await;
        let day = KEPT_METRIC_MINUTES + 1;
        let refused = stores.record_projects(report("srv_a", day, 2), at(day)).await;
        assert!(
            matches!(&refused, Err(MetricStoreError::Unavailable(why)) if why.contains("full")),
            "{refused:?}"
        );
        assert_eq!(all(&stores).await, before);
    });
}

#[test]
fn a_report_with_nothing_to_keep_asks_the_database_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.pool.pool().close().await;
        assert_eq!(stores.record_projects(Vec::new(), at(0)).await, Ok(()));
    });
}
