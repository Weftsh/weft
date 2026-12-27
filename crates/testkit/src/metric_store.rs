//! The `MetricStore` contract: `weft_testkit::metric_store_contract!((store, guard))`.

use weft_domain::{CLOCK_AHEAD, Fullness, MinuteTotals, ProjectId, Timestamp};
use weft_ports::{KEPT_METRIC_MINUTES, MINUTE_MS, MetricRow, MetricStore};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

/// Some minute on 3 December 2026, as a count of minutes.
const TODAY: u64 = 29_413_440;

/// What `revision` did on `server` in the minute `TODAY + minute`: `requests` answered, every field set.
pub fn row(revision: &str, server: &str, minute: u64, requests: u64) -> MetricRow {
    MetricRow {
        revision: revision.to_owned(),
        server: server.to_owned(),
        minute: (TODAY + minute) * MINUTE_MS,
        totals: MinuteTotals {
            requests,
            ok: requests.saturating_sub(3),
            redirects: 1,
            client_errors: 1,
            server_errors: 1,
            p50_us: 1_250,
            p95_us: 48_000,
            bytes_out: requests * 512,
            cpu_ms: Some(340),
            memory_mb: Some(96),
            fullest: Some(Fullness { used_mb: 84, limit_mb: 512 }),
        },
    }
}

/// The control plane's clock, some seconds into the minute `TODAY + minute`.
fn at(minute: u64) -> Timestamp {
    Timestamp::from_millis((TODAY + minute) * MINUTE_MS + 17_250)
}

fn minutes(rows: &[MetricRow]) -> Vec<u64> {
    rows.iter().map(|r| r.minute / MINUTE_MS - TODAY).collect()
}

pub async fn keeps_each_minute_whole_and_reads_them_in_order(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let mut unknown = row("rev_1", "srv_a", 2, 7);
    unknown.totals.cpu_ms = None;
    unknown.totals.memory_mb = None;
    unknown.totals.fullest = None;
    store.record(&shop, vec![row("rev_1", "srv_a", 3, 30), unknown.clone()], at(5)).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 10)], at(5)).await.unwrap();
    let read = store.read(&shop, None, 0).await.unwrap();
    assert_eq!(read, [row("rev_1", "srv_a", 1, 10), unknown, row("rev_1", "srv_a", 3, 30)]);
}

pub async fn keeps_the_last_sent_of_a_minute(store: &impl MetricStore) {
    let shop = project("prj_shop");
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 5)], at(5)).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 9)], at(5)).await.unwrap();
    assert_eq!(store.read(&shop, None, 0).await.unwrap(), [row("rev_1", "srv_a", 1, 9)]);
}

pub async fn keeps_the_fullest_instance_last_sent_of_a_minute(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let held = |fullest: Option<(u64, u64)>| {
        let mut row = row("rev_1", "srv_a", 1, 5);
        row.totals.fullest = fullest.map(|(used_mb, limit_mb)| Fullness { used_mb, limit_mb });
        row
    };
    for sent in [Some((84, 512)), Some((61, 256)), None, Some((90, 512))] {
        store.record(&shop, vec![held(sent)], at(5)).await.unwrap();
        assert_eq!(
            store.read(&shop, None, 0).await.unwrap(),
            [held(sent)],
            "both in place of what was there"
        );
    }
}

pub async fn keeps_each_deployment_and_server_apart(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let rows = vec![row("rev_2", "srv_a", 1, 3), row("rev_1", "srv_b", 1, 2), row("rev_1", "srv_a", 1, 1)];
    store.record(&shop, rows, at(5)).await.unwrap();
    let all = store.read(&shop, None, 0).await.unwrap();
    assert_eq!(all, [row("rev_1", "srv_a", 1, 1), row("rev_1", "srv_b", 1, 2), row("rev_2", "srv_a", 1, 3)]);
    assert_eq!(store.read(&shop, Some("rev_2"), 0).await.unwrap(), [row("rev_2", "srv_a", 1, 3)]);
    assert!(store.read(&shop, Some("rev_9"), 0).await.unwrap().is_empty());
}

pub async fn reads_from_a_minute_on(store: &impl MetricStore) {
    let shop = project("prj_shop");
    store.record(&shop, (1..=5).map(|m| row("rev_1", "srv_a", m, m)).collect(), at(5)).await.unwrap();
    let since = (TODAY + 3) * MINUTE_MS;
    assert_eq!(minutes(&store.read(&shop, None, since).await.unwrap()), [3, 4, 5]);
}

pub async fn keeps_projects_apart(store: &impl MetricStore) {
    store.record(&project("prj_a"), vec![row("rev_1", "srv_a", 1, 1)], at(5)).await.unwrap();
    store.record(&project("prj_b"), vec![row("rev_1", "srv_a", 1, 2)], at(5)).await.unwrap();
    assert_eq!(store.read(&project("prj_a"), None, 0).await.unwrap(), [row("rev_1", "srv_a", 1, 1)]);
}

pub async fn keeps_the_minutes_of_several_projects_at_once(store: &impl MetricStore) {
    let [a, b, c] = ["prj_a", "prj_b", "prj_c"].map(project);
    let of =
        |project: &ProjectId, minute, requests| (project.clone(), row("rev_1", "srv_a", minute, requests));
    let first = vec![of(&c, 1, 3), of(&a, 1, 1), of(&b, 1, 2), of(&a, 2, 4), of(&c, 1, 5)];
    store.record_projects(first, at(5)).await.unwrap();
    let read = store.read(&c, None, 0).await.unwrap();
    assert_eq!(read, [row("rev_1", "srv_a", 1, 5)], "the later of two in one report");
    store.record_projects(vec![of(&b, 1, 7), of(&a, 2, 9)], at(5)).await.unwrap();
    let kept = [(&a, vec![(1, 1), (2, 9)]), (&b, vec![(1, 7)]), (&c, vec![(1, 5)])];
    for (project, its) in kept {
        let its: Vec<_> = its.into_iter().map(|(minute, n)| row("rev_1", "srv_a", minute, n)).collect();
        assert_eq!(store.read(project, None, 0).await.unwrap(), its, "{project}");
    }
}

pub async fn forgets_the_old_minutes_of_the_projects_named_alone(store: &impl MetricStore) {
    let [a, b, unnamed] = ["prj_a", "prj_b", "prj_c"].map(project);
    let of = |project: &ProjectId, minute| (project.clone(), row("rev_1", "srv_a", minute, 1));
    let old = [&a, &b, &unnamed].into_iter().flat_map(|project| [of(project, 0), of(project, 9)]);
    store.record_projects(old.collect(), at(9)).await.unwrap();
    let day = KEPT_METRIC_MINUTES + 5;
    store.record_projects(vec![of(&b, day), of(&a, day)], at(day)).await.unwrap();
    for (project, left) in [(&a, [9, day]), (&b, [9, day]), (&unnamed, [0, 9])] {
        assert_eq!(minutes(&store.read(project, None, 0).await.unwrap()), left, "{project}");
    }
}

pub async fn reads_several_projects_at_once(store: &impl MetricStore) {
    store
        .record(&project("prj_b"), vec![row("rev_2", "srv_a", 2, 2), row("rev_2", "srv_a", 1, 1)], at(5))
        .await
        .unwrap();
    store
        .record(&project("prj_a"), vec![row("rev_1", "srv_b", 2, 3), row("rev_1", "srv_b", 0, 9)], at(5))
        .await
        .unwrap();
    store.record(&project("prj_c"), vec![row("rev_3", "srv_a", 2, 4)], at(5)).await.unwrap();
    let since = (TODAY + 1) * MINUTE_MS;
    let read =
        store.read_projects(&[project("prj_b"), project("prj_a"), project("prj_z")], since).await.unwrap();
    let expected = [
        (project("prj_a"), row("rev_1", "srv_b", 2, 3)),
        (project("prj_b"), row("rev_2", "srv_a", 1, 1)),
        (project("prj_b"), row("rev_2", "srv_a", 2, 2)),
    ];
    assert_eq!(read, expected, "each asked for, from the minute on, by project then minute");
    assert!(store.read_projects(&[], 0).await.unwrap().is_empty());
}

pub async fn forgets_minutes_more_than_a_day_before_the_control_planes_clock(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let first = vec![row("rev_1", "srv_a", 0, 1), row("rev_1", "srv_a", 1, 1)];
    store.record(&shop, first, at(1)).await.unwrap();
    let (day, next) = (KEPT_METRIC_MINUTES, KEPT_METRIC_MINUTES + 1);
    store.record(&shop, vec![row("rev_2", "srv_b", day, 1)], at(day)).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [0, 1, day]);
    store.record(&shop, vec![row("rev_2", "srv_b", next, 1)], at(next)).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [1, day, next]);
    let later = day * 3;
    let other = project("prj_other");
    store.record(&other, vec![row("rev_1", "srv_a", later, 1)], at(later)).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [1, day, next], "each project apart");
}

/// The newest minute was once what the rest were judged by: one a server dated a year ahead wiped the project's, and
/// every true one after it.
pub async fn a_minute_a_server_dates_ahead_has_no_other_forgotten(store: &impl MetricStore) {
    let (shop, year) = (project("prj_shop"), 366 * KEPT_METRIC_MINUTES);
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 1)], at(1)).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_b", year, 1)], at(2)).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [1]);
    let ahead = 2 + CLOCK_AHEAD.as_secs() / 60;
    let rows = vec![row("rev_1", "srv_b", ahead, 1), row("rev_1", "srv_b", ahead + 1, 1)];
    store.record(&shop, rows, at(2)).await.unwrap();
    let kept = minutes(&store.read(&shop, None, 0).await.unwrap());
    assert_eq!(kept, [1, ahead], "a clock a few minutes fast is believed");
}

/// Rows an older release let in from the future go as the next true minute is kept.
pub async fn forgets_minutes_dated_after_the_control_planes_clock(store: &impl MetricStore) {
    let (shop, year) = (project("prj_shop"), 366 * KEPT_METRIC_MINUTES);
    store.record(&shop, vec![row("rev_1", "srv_a", year, 1)], at(year)).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_a", 3, 1)], at(3)).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [3]);
}

#[macro_export]
macro_rules! metric_store_contract {
    (async $make:expr, $run:path) => {
        mod metric_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(metric_store; async $make, $run;
                keeps_each_minute_whole_and_reads_them_in_order, keeps_the_last_sent_of_a_minute,
                keeps_the_fullest_instance_last_sent_of_a_minute,
                keeps_each_deployment_and_server_apart, reads_from_a_minute_on, keeps_projects_apart,
                keeps_the_minutes_of_several_projects_at_once,
                forgets_the_old_minutes_of_the_projects_named_alone,
                reads_several_projects_at_once, forgets_minutes_more_than_a_day_before_the_control_planes_clock,
                a_minute_a_server_dates_ahead_has_no_other_forgotten,
                forgets_minutes_dated_after_the_control_planes_clock);
        }
    };
    ($make:expr) => {
        mod metric_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(metric_store; sync $make;
                keeps_each_minute_whole_and_reads_them_in_order, keeps_the_last_sent_of_a_minute,
                keeps_the_fullest_instance_last_sent_of_a_minute,
                keeps_each_deployment_and_server_apart, reads_from_a_minute_on, keeps_projects_apart,
                keeps_the_minutes_of_several_projects_at_once,
                forgets_the_old_minutes_of_the_projects_named_alone,
                reads_several_projects_at_once, forgets_minutes_more_than_a_day_before_the_control_planes_clock,
                a_minute_a_server_dates_ahead_has_no_other_forgotten,
                forgets_minutes_dated_after_the_control_planes_clock);
        }
    };
}
