use weft_adapter_fakes::MemoryMetrics;
use weft_testkit::block_on;

use super::*;

const MINUTE: u64 = MINUTE_MS;
/// 14:00 on some day, in milliseconds.
const TWO: u64 = 29_413_440 * MINUTE;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn project() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn row(revision: &str, server: &str, minute: u64, requests: u64, p95_us: u64) -> MetricRow {
    MetricRow {
        revision: revision.to_owned(),
        server: server.to_owned(),
        minute,
        totals: MinuteTotals {
            requests,
            ok: requests,
            p50_us: 100,
            p95_us,
            memory_mb: Some(50),
            ..MinuteTotals::default()
        },
    }
}

/// The project's last `minutes` minutes at `now`, of `revision` or of all, as they are shown.
async fn read_of(
    store: &MemoryMetrics,
    revision: Option<&str>,
    minutes: Option<u64>,
    now: Timestamp,
) -> Result<Read, MetricStoreError> {
    Ok(Read::of(store.read(&project(), revision, since(minutes, now)).await?, now))
}

#[test]
fn reads_each_minute_summed_across_deployments_and_servers() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    let rows = vec![
        row("rev_1", "srv_a", TWO, 10, 4_000),
        row("rev_2", "srv_a", TWO, 5, 9_000),
        row("rev_1", "srv_b", TWO + MINUTE, 2, 1_000),
    ];
    let now = Timestamp::from_millis(TWO + MINUTE + 30_000);
    block_on(metrics.record(&project(), rows, now)).unwrap();
    let read = block_on(read_of(&store, None, None, now)).unwrap();
    let seen: Vec<_> =
        read.minutes.iter().map(|m| (m.at, m.totals.requests, m.totals.p95_us, m.totals.memory_mb)).collect();
    assert_eq!(seen, [(TWO, 15, 9_000, Some(100)), (TWO + MINUTE, 2, 1_000, Some(50))]);
}

#[test]
fn reads_one_deployment_alone() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    block_on(metrics.record(
        &project(),
        vec![row("rev_1", "srv_a", TWO, 10, 1), row("rev_2", "srv_a", TWO, 5, 1)],
        at(TWO),
    ))
    .unwrap();
    let read = block_on(read_of(&store, Some("rev_2"), None, Timestamp::from_millis(TWO))).unwrap();
    assert_eq!(read.minutes.iter().map(|m| m.totals.requests).collect::<Vec<_>>(), [5]);
}

#[test]
fn reads_the_last_hour_unless_asked_for_more_and_never_more_than_a_day() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    let now = TWO + 2 * 24 * 60 * MINUTE;
    let rows =
        [now, now - 59 * MINUTE, now - 60 * MINUTE, now - (24 * 60 - 1) * MINUTE, now - 30 * 60 * MINUTE];
    let rows = rows.iter().map(|at| row("rev_1", "srv_a", *at, 1, 1)).collect();
    let kept = block_on(metrics.record(&project(), rows, at(now))).unwrap();
    assert_eq!(kept, 4, "none from more than a day ago");
    let count = |minutes| {
        block_on(read_of(&store, None, minutes, Timestamp::from_millis(now))).unwrap().minutes.len()
    };
    assert_eq!(count(None), 2, "the minute in progress and the 59 before it");
    assert_eq!(count(Some(61)), 3);
    assert_eq!(count(Some(100_000)), 4, "a day, the minute in progress included");
    assert_eq!(count(Some(0)), 1, "the minute in progress at least");
}

#[test]
fn keeps_a_row_at_the_start_of_its_minute() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    block_on(metrics.record(&project(), vec![row("rev_1", "srv_a", TWO + 17_250, 3, 1)], at(TWO + 17_250)))
        .unwrap();
    block_on(metrics.record(&project(), vec![row("rev_1", "srv_a", TWO + 41_000, 4, 1)], at(TWO + 41_000)))
        .unwrap();
    let read = block_on(read_of(&store, None, None, Timestamp::from_millis(TWO))).unwrap();
    assert_eq!(read.minutes.iter().map(|m| (m.at, m.totals.requests)).collect::<Vec<_>>(), [(TWO, 4)]);
}

/// A project whose every minute is too old, or dated ahead, is as good as not named: none of its own goes.
#[test]
fn keeps_what_it_may_of_each_project_and_counts_that_alone() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    let (shop, blog) = (project(), ProjectId::parse("prj_blog").unwrap());
    let day = KEPT_METRIC_MINUTES * MINUTE;
    let of = |project: &ProjectId, minute| (project.clone(), row("rev_1", "srv_a", minute, 1, 1));
    let first = vec![of(&shop, TWO), of(&blog, TWO)];
    assert_eq!(block_on(metrics.record_projects(first, at(TWO))), Ok(2));
    let now = TWO + day + MINUTE;
    let later = vec![of(&blog, TWO), of(&shop, now + 17_250), of(&blog, now + day)];
    assert_eq!(block_on(metrics.record_projects(later, at(now + 17_250))), Ok(1));
    let kept = |project| {
        let rows = block_on(store.read(project, None, 0)).unwrap();
        rows.iter().map(|row| row.minute).collect::<Vec<_>>()
    };
    assert_eq!((kept(&shop), kept(&blog)), (vec![now], vec![TWO]));
}

#[test]
fn refuses_more_minutes_than_one_batch_may_send_of_all_its_projects_together() {
    let store = MemoryMetrics::default();
    let of = |n: usize| {
        let project = ProjectId::parse(&format!("prj_{}", n % 50)).unwrap();
        (project, row("rev_1", "srv_a", TWO + n as u64 * MINUTE, 1, 1))
    };
    let rows = (0..=MAX_ROWS_PER_BATCH).map(of).collect();
    let refused = block_on(Metrics { store: &store }.record_projects(rows, at(TWO)));
    assert_eq!(refused, Err(MetricsError::TooMany));
}

#[test]
fn shows_no_minute_an_older_release_kept_from_the_future() {
    let store = MemoryMetrics::default();
    let year = TWO + 366 * 24 * 60 * MINUTE;
    let rows = vec![row("rev_1", "srv_a", TWO, 3, 1), row("rev_1", "srv_a", year, 9, 1)];
    // As it stood then, both were in the store: the newest decided what was kept.
    for row in rows {
        let then = at(row.minute);
        block_on(MetricStore::record(&store, &project(), vec![row], then)).unwrap();
    }
    let read = block_on(read_of(&store, None, None, at(TWO))).unwrap();
    assert!(read.minutes.is_empty(), "{read:?}");
}

#[test]
fn refuses_more_minutes_than_one_batch_may_send() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    let rows =
        (0..=MAX_ROWS_PER_BATCH as u64).map(|n| row("rev_1", "srv_a", TWO + n * MINUTE, 1, 1)).collect();
    assert_eq!(block_on(metrics.record(&project(), rows, at(TWO))), Err(MetricsError::TooMany));
}

#[test]
fn reads_the_fullest_instance_of_the_deployments_asked_about_and_when_it_was() {
    let store = MemoryMetrics::default();
    let metrics = Metrics { store: &store };
    let held = |revision: &str, server: &str, minute: u64, used_mb: u64, limit_mb: u64| {
        let mut row = row(revision, server, minute, 1, 1);
        row.totals.fullest = Some(Fullness { used_mb, limit_mb });
        row
    };
    let rows = vec![
        held("rev_1", "srv_a", TWO, 84, 512),
        held("rev_1", "srv_b", TWO + MINUTE, 84, 512),
        held("rev_1", "srv_a", TWO + 2 * MINUTE, 40, 512),
        held("rev_2", "srv_a", TWO, 61, 256),
        row("rev_3", "srv_a", TWO, 1, 1),
    ];
    let now = at(TWO + 2 * MINUTE);
    block_on(metrics.record(&project(), rows, now)).unwrap();
    let read = block_on(read_of(&store, None, None, now)).unwrap();
    let of = |at, used_mb, limit_mb| Some(Fullest { at, held: Fullness { used_mb, limit_mb } });
    assert_eq!(read.fullest(|id| id == "rev_1"), of(TWO + MINUTE, 84, 512), "the newest of those as full");
    assert_eq!(read.fullest(|_| true), of(TWO, 61, 256), "nearest its own limit, not the most memory");
    assert_eq!(read.fullest(|id| id == "rev_3"), None, "nothing measured it");
}
