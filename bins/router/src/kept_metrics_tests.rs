use super::*;
use crate::kept_minute::Counted;

const MINUTE: u64 = 60_000;
const NOW: u64 = 20_000 * DAY_MS + 10 * MINUTE;

fn minute(at: u64, revision: &str, requests: u64) -> KeptMinute {
    let mut all = Counted::default();
    for _ in 0..requests {
        all.count(200, 1_000);
    }
    KeptMinute { minute: at, revision: revision.to_owned(), all, ..KeptMinute::default() }
}

fn project() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

#[test]
fn keeps_each_minute_in_its_days_file_and_reads_back_those_of_the_period() {
    let dir = weft_testkit::TempDir::new("kept-metrics");
    let ended = vec![
        ("prj_shop".to_owned(), minute(NOW - 3 * DAY_MS, "rev_1", 4)),
        ("prj_shop".to_owned(), minute(NOW - 2 * MINUTE, "rev_1", 2)),
        ("prj_shop".to_owned(), minute(NOW - 2 * MINUTE, "rev_2", 1)),
        ("prj_blog".to_owned(), minute(NOW - 2 * MINUTE, "rev_9", 9)),
    ];
    keep(dir.path(), ended, NOW).unwrap();
    let today = dir.path().join(METRICS_DIR).join("prj_shop").join(format!("{}.jsonl", NOW - NOW % DAY_MS));
    assert_eq!(std::fs::read_to_string(today).unwrap().lines().count(), 2);
    let requests =
        |from| read(dir.path(), &project(), from).iter().map(|m| m.all.totals.requests).sum::<u64>();
    assert_eq!(requests(NOW - 4 * DAY_MS), 7);
    assert_eq!(requests(NOW - DAY_MS), 3, "the day files before the period are not read");
}

#[test]
fn keeps_nothing_for_a_folder_that_is_not_a_project() {
    let dir = weft_testkit::TempDir::new("kept-metrics-escape");
    keep(dir.path(), vec![("../escape".to_owned(), minute(NOW, "rev_1", 1))], NOW).unwrap();
    assert!(!dir.path().join("escape").exists());
    assert!(!dir.path().join(METRICS_DIR).exists());
}

#[test]
fn lets_go_of_days_past_two_weeks_when_a_new_day_starts() {
    let dir = weft_testkit::TempDir::new("kept-metrics-sweep");
    keep(dir.path(), vec![("prj_shop".to_owned(), minute(NOW - 15 * DAY_MS, "rev_1", 1))], NOW - 15 * DAY_MS)
        .unwrap();
    keep(dir.path(), vec![("prj_shop".to_owned(), minute(NOW - 13 * DAY_MS, "rev_1", 2))], NOW - 13 * DAY_MS)
        .unwrap();
    assert_eq!(read(dir.path(), &project(), 0).len(), 2);
    keep(dir.path(), vec![("prj_blog".to_owned(), minute(NOW, "rev_9", 1))], NOW).unwrap();
    let left: Vec<u64> = read(dir.path(), &project(), 0).iter().map(|m| m.all.totals.requests).collect();
    assert_eq!(left, [2], "the day 15 days back went; 13 days back stays");
}

#[test]
fn leaves_out_a_line_half_written() {
    let dir = weft_testkit::TempDir::new("kept-metrics-half");
    keep(dir.path(), vec![("prj_shop".to_owned(), minute(NOW, "rev_1", 1))], NOW).unwrap();
    let today = dir.path().join(METRICS_DIR).join("prj_shop").join(format!("{}.jsonl", NOW - NOW % DAY_MS));
    let mut file = std::fs::OpenOptions::new().append(true).open(today).unwrap();
    file.write_all(b"{\"minute\":12,\"revis").unwrap();
    assert_eq!(read(dir.path(), &project(), 0).len(), 1);
}

#[test]
fn counts_a_minute_once_whether_read_from_memory_or_its_file() {
    let files = vec![minute(MINUTE, "rev_1", 3)];
    let memory = vec![minute(MINUTE, "rev_1", 3), minute(2 * MINUTE, "rev_1", 5)];
    let together: Vec<u64> = together(files, memory).iter().map(|m| m.all.totals.requests).collect();
    assert_eq!(together, [3, 5]);
}

#[test]
fn lets_go_of_a_projects_oldest_days_past_its_room_but_never_its_newest() {
    let dir = weft_testkit::TempDir::new("kept-metrics-room");
    for back in [3, 2, 1] {
        keep(dir.path(), vec![("prj_shop".to_owned(), minute(NOW - back * DAY_MS, "rev_1", back))], NOW)
            .unwrap();
    }
    let size = |dir: &Path| {
        files(&dir.join(METRICS_DIR).join("prj_shop")).iter().map(|(_, _, size)| size).sum::<u64>()
    };
    let one_day = size(dir.path()) / 3;
    sweep_within(dir.path(), NOW, one_day * 2);
    let left: Vec<u64> = read(dir.path(), &project(), 0).iter().map(|m| m.all.totals.requests).collect();
    assert_eq!(left, [2, 1], "the oldest went");
    sweep_within(dir.path(), NOW, 0);
    let left: Vec<u64> = read(dir.path(), &project(), 0).iter().map(|m| m.all.totals.requests).collect();
    assert_eq!(left, [1], "the newest stays");
}

#[test]
fn counts_the_line_another_router_kept_of_a_minute_beside_this_ones() {
    let theirs = KeptMinute { by: 7, ..minute(MINUTE, "rev_1", 3) };
    let ours = KeptMinute { by: 9, ..minute(MINUTE, "rev_1", 2) };
    let both: Vec<u64> = together(vec![theirs], vec![ours]).iter().map(|m| m.all.totals.requests).collect();
    assert_eq!(both, [3, 2], "a router that stopped part way through the minute kept its count first");
}

#[test]
fn a_day_that_has_taken_its_projects_room_takes_no_more() {
    let dir = weft_testkit::TempDir::new("kept-metrics-full");
    let keep = |project: &str, requests| {
        keep_within(dir.path(), vec![(project.to_owned(), minute(NOW, "rev_1", requests))], NOW, 1).unwrap();
    };
    keep("prj_shop", 1);
    keep("prj_shop", 2);
    keep("prj_blog", 3);
    let kept = |project: &str| {
        let project = ProjectId::parse(project).unwrap();
        read(dir.path(), &project, 0).iter().map(|m| m.all.totals.requests).collect::<Vec<u64>>()
    };
    assert_eq!(
        (kept("prj_shop"), kept("prj_blog")),
        (vec![1], vec![3]),
        "and no other project's stops for it"
    );
}
