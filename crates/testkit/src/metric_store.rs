//! The `MetricStore` contract: `weft_testkit::metric_store_contract!((store, guard))`.

use weft_domain::{MinuteTotals, ProjectId};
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
        },
    }
}

fn minutes(rows: &[MetricRow]) -> Vec<u64> {
    rows.iter().map(|r| r.minute / MINUTE_MS - TODAY).collect()
}

pub async fn keeps_each_minute_whole_and_reads_them_in_order(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let mut unknown = row("rev_1", "srv_a", 2, 7);
    unknown.totals.cpu_ms = None;
    unknown.totals.memory_mb = None;
    store.record(&shop, vec![row("rev_1", "srv_a", 3, 30), unknown.clone()]).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 10)]).await.unwrap();
    let read = store.read(&shop, None, 0).await.unwrap();
    assert_eq!(read, [row("rev_1", "srv_a", 1, 10), unknown, row("rev_1", "srv_a", 3, 30)]);
}

pub async fn keeps_the_last_sent_of_a_minute(store: &impl MetricStore) {
    let shop = project("prj_shop");
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 5)]).await.unwrap();
    store.record(&shop, vec![row("rev_1", "srv_a", 1, 9)]).await.unwrap();
    assert_eq!(store.read(&shop, None, 0).await.unwrap(), [row("rev_1", "srv_a", 1, 9)]);
}

pub async fn keeps_each_deployment_and_server_apart(store: &impl MetricStore) {
    let shop = project("prj_shop");
    let rows = vec![row("rev_2", "srv_a", 1, 3), row("rev_1", "srv_b", 1, 2), row("rev_1", "srv_a", 1, 1)];
    store.record(&shop, rows).await.unwrap();
    let all = store.read(&shop, None, 0).await.unwrap();
    assert_eq!(all, [row("rev_1", "srv_a", 1, 1), row("rev_1", "srv_b", 1, 2), row("rev_2", "srv_a", 1, 3)]);
    assert_eq!(store.read(&shop, Some("rev_2"), 0).await.unwrap(), [row("rev_2", "srv_a", 1, 3)]);
    assert!(store.read(&shop, Some("rev_9"), 0).await.unwrap().is_empty());
}

pub async fn reads_from_a_minute_on(store: &impl MetricStore) {
    let shop = project("prj_shop");
    store.record(&shop, (1..=5).map(|m| row("rev_1", "srv_a", m, m)).collect()).await.unwrap();
    let since = (TODAY + 3) * MINUTE_MS;
    assert_eq!(minutes(&store.read(&shop, None, since).await.unwrap()), [3, 4, 5]);
}

pub async fn keeps_projects_apart(store: &impl MetricStore) {
    store.record(&project("prj_a"), vec![row("rev_1", "srv_a", 1, 1)]).await.unwrap();
    store.record(&project("prj_b"), vec![row("rev_1", "srv_a", 1, 2)]).await.unwrap();
    assert_eq!(store.read(&project("prj_a"), None, 0).await.unwrap(), [row("rev_1", "srv_a", 1, 1)]);
}

pub async fn reads_several_projects_at_once(store: &impl MetricStore) {
    store
        .record(&project("prj_b"), vec![row("rev_2", "srv_a", 2, 2), row("rev_2", "srv_a", 1, 1)])
        .await
        .unwrap();
    store
        .record(&project("prj_a"), vec![row("rev_1", "srv_b", 2, 3), row("rev_1", "srv_b", 0, 9)])
        .await
        .unwrap();
    store.record(&project("prj_c"), vec![row("rev_3", "srv_a", 2, 4)]).await.unwrap();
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

pub async fn forgets_minutes_more_than_a_day_before_the_newest(store: &impl MetricStore) {
    let shop = project("prj_shop");
    store.record(&shop, vec![row("rev_1", "srv_a", 0, 1), row("rev_1", "srv_a", 1, 1)]).await.unwrap();
    store.record(&shop, vec![row("rev_2", "srv_b", KEPT_METRIC_MINUTES, 1)]).await.unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), [0, 1, KEPT_METRIC_MINUTES]);
    store.record(&shop, vec![row("rev_2", "srv_b", KEPT_METRIC_MINUTES + 1, 1)]).await.unwrap();
    let kept = minutes(&store.read(&shop, None, 0).await.unwrap());
    assert_eq!(kept, [1, KEPT_METRIC_MINUTES, KEPT_METRIC_MINUTES + 1]);
    store
        .record(&project("prj_other"), vec![row("rev_1", "srv_a", KEPT_METRIC_MINUTES * 3, 1)])
        .await
        .unwrap();
    assert_eq!(minutes(&store.read(&shop, None, 0).await.unwrap()), kept, "each project's own newest minute");
}

#[macro_export]
macro_rules! metric_store_contract {
    (async $make:expr, $run:path) => {
        mod metric_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(metric_store; async $make, $run;
                keeps_each_minute_whole_and_reads_them_in_order, keeps_the_last_sent_of_a_minute,
                keeps_each_deployment_and_server_apart, reads_from_a_minute_on, keeps_projects_apart,
                reads_several_projects_at_once, forgets_minutes_more_than_a_day_before_the_newest);
        }
    };
    ($make:expr) => {
        mod metric_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(metric_store; sync $make;
                keeps_each_minute_whole_and_reads_them_in_order, keeps_the_last_sent_of_a_minute,
                keeps_each_deployment_and_server_apart, reads_from_a_minute_on, keeps_projects_apart,
                reads_several_projects_at_once, forgets_minutes_more_than_a_day_before_the_newest);
        }
    };
}
