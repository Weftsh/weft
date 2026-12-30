use super::*;
use crate::ids::ServerId;
use crate::placement::ServerLabel;

/// What `percent` of `cpus` processors give in a minute, in milliseconds.
pub(crate) fn cpu(percent: u64, cpus: u32) -> u64 {
    percent * u64::from(cpus) * MINUTE_MS / 100
}

pub(crate) fn app(project: &str, cpu_ms: u64, requests: Vec<u64>, p95_us: Vec<u64>) -> AppLoad {
    AppLoad {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        name: format!("{project}'s production"),
        memory_mb: 512,
        movable: true,
        pinned_by: None,
        passed_over: None,
        may_spread: false,
        spread: false,
        requests,
        p95_us,
        cpu_ms,
    }
}

/// A flat app: asked `requests` times a minute for 15 minutes, answering within 20 ms.
pub(crate) fn steady(project: &str, cpu_ms: u64, requests: u64) -> AppLoad {
    app(project, cpu_ms, vec![requests; 15], vec![20_000; 15])
}

/// An active 4096 MB server with `cpus` processors whose apps used `percents` of them, minute by minute.
pub(crate) fn loaded(id: &str, cpus: u32, percents: &[u64], apps: Vec<AppLoad>) -> PoolServer {
    let mut cpu_ms: Vec<Option<u64>> = vec![Some(0); 15 - percents.len()];
    cpu_ms.extend(percents.iter().map(|p| Some(cpu(*p, cpus))));
    PoolServer {
        id: ServerId::parse(id).unwrap(),
        state: PoolState::Active,
        removable: true,
        movable: true,
        edge: false,
        has_services: false,
        memory_total_mb: 4096,
        memory_reserved_mb: 512 * u64::try_from(apps.len()).unwrap(),
        apps: u32::try_from(apps.len()).unwrap(),
        takes_spreads: false,
        takes_memory: false,
        labels: ServerLabel::every(),
        arch: None,
        load: ServerLoad { cpus: Some(cpus), cpu_ms, apps },
    }
}

fn policy() -> ScalingPolicy {
    ScalingPolicy::default()
}

#[test]
fn a_server_whose_apps_use_most_of_its_processors_three_minutes_running_is_busy() {
    let apps = vec![steady("prj_a", cpu(150, 2), 900), steady("prj_b", cpu(120, 2), 300)];
    let server = loaded("s1", 2, &[85, 90, 95], apps);
    assert_eq!(busy(&server, &policy()), Some(Busy::Cpu { percents: vec![85, 90, 95], cpus: 2 }));
}

#[test]
fn a_spike_of_a_minute_or_two_is_not() {
    let apps = vec![steady("prj_a", cpu(100, 2), 900), steady("prj_b", cpu(50, 2), 300)];
    assert_eq!(busy(&loaded("s1", 2, &[40, 95, 99], apps.clone()), &policy()), None);
    assert_eq!(busy(&loaded("s1", 2, &[95, 99, 40], apps), &policy()), None, "and one that has passed");
}

#[test]
fn a_server_running_one_app_or_none_that_may_move_is_never_busy() {
    let one = loaded("s1", 2, &[95, 95, 95], vec![steady("prj_a", cpu(285, 2), 900)]);
    assert_eq!(busy(&one, &policy()), None, "one app filling a server is its replicas' work there");
    let mut pinned = vec![steady("prj_a", cpu(150, 2), 900), steady("prj_b", cpu(135, 2), 300)];
    for app in &mut pinned {
        app.movable = false;
    }
    assert_eq!(busy(&loaded("s1", 2, &[95, 95, 95], pinned), &policy()), None, "a new server would not help");
}

#[test]
fn a_server_whose_processors_are_not_known_is_weighed_by_its_answers_alone() {
    let mut server = loaded("s1", 2, &[95, 95, 95], vec![steady("prj_a", 1, 900), steady("prj_b", 1, 300)]);
    server.load.cpus = None;
    assert_eq!(busy(&server, &policy()), None);
}

/// Asked 1000 times a minute within 100 ms for 12 minutes, then `requests` within `p95_us` for 3.
fn slowing(requests: u64, p95_us: u64) -> AppLoad {
    let mut asked = vec![1_000; 12];
    asked.extend([requests; 3]);
    let mut took = vec![100_000; 12];
    took.extend([p95_us; 3]);
    app("prj_slow", cpu(20, 2), asked, took)
}

#[test]
fn an_app_answering_slower_as_it_is_asked_more_makes_its_server_busy() {
    let apps = vec![steady("prj_a", cpu(30, 2), 900), slowing(1_600, 450_000)];
    let server = loaded("s1", 2, &[50, 50, 50], apps);
    assert_eq!(
        busy(&server, &policy()),
        Some(Busy::Slower { app: 1, p95_us: 450_000, before_us: 100_000, requests: 1_600, before: 1_000 })
    );
}

#[test]
fn slower_answers_alone_or_a_little_slower_do_not() {
    let quiet = |slow| loaded("s1", 2, &[50, 50, 50], vec![steady("prj_a", cpu(30, 2), 900), slow]);
    assert_eq!(
        busy(&quiet(slowing(1_000, 450_000)), &policy()),
        None,
        "asked no more: the app's own trouble"
    );
    assert_eq!(busy(&quiet(slowing(1_600, 190_000)), &policy()), None, "less than twice as slow");
    let mut fast = slowing(1_600, 150_000);
    fast.p95_us = [vec![50_000; 12], vec![150_000; 3]].concat();
    assert_eq!(
        busy(&quiet(fast), &policy()),
        None,
        "three times as slow, but faster than a fifth of a second"
    );
}

/// Asked `start` times a minute, `step` more each minute, for 15 minutes.
fn climbing(project: &str, cpu_ms: u64, start: u64, step: u64) -> AppLoad {
    let requests = (0..15).map(|minute| start + step * minute).collect();
    app(project, cpu_ms, requests, vec![20_000; 15])
}

#[test]
fn rising_requests_make_a_server_busy_before_its_processors_are() {
    // Three minutes at 50% of two processors, and asked 10% more each minute: 50% × 340 ÷ 230 = 73%, so not yet.
    let rising = vec![climbing("prj_a", cpu(75, 2), 100, 10), climbing("prj_b", cpu(75, 2), 100, 10)];
    assert_eq!(busy(&loaded("s1", 2, &[50, 50, 50], rising), &policy()), None);
    // At 60%: 60% × 340 ÷ 230 = 88%.
    let faster = vec![climbing("prj_a", cpu(90, 2), 100, 10), climbing("prj_b", cpu(90, 2), 100, 10)];
    assert_eq!(
        busy(&loaded("s1", 2, &[60, 60, 60], faster), &policy()),
        Some(Busy::Rising { now: 60, then: 88, cpus: 2 })
    );
}

#[test]
fn reads_the_trend_ten_minutes_past_the_last_minute() {
    let requests: Vec<u64> = (0..15).map(|minute| 100 + 10 * minute).collect();
    // The last three minutes average 230, and the line reaches 340 at minute 24.
    let (num, den) = growth(&requests, 3, 10);
    assert_eq!(num * 230, den * 340, "{num}/{den}");
}

#[test]
fn a_step_that_has_levelled_off_or_an_app_new_in_the_window_is_not_read_as_a_climb() {
    let stepped: Vec<u64> = [vec![100; 5], vec![1_000; 10]].concat();
    assert_eq!(growth(&stepped, 3, 10), (1, 1), "the later half is flat");
    let new: Vec<u64> = [vec![0; 9], vec![200, 400, 600, 800, 1_000, 1_200]].concat();
    assert_eq!(growth(&new, 3, 10), (1, 1), "asked nothing in some minutes");
    let falling: Vec<u64> = (0..15).map(|minute| 1_000 - 10 * minute).collect();
    assert_eq!(growth(&falling, 3, 10), (1, 1));
}

#[test]
fn a_server_running_no_app_or_whose_apps_are_quiet_may_take_one() {
    let mut empty = loaded("s1", 2, &[], vec![]);
    empty.load.cpu_ms = vec![None; 15];
    assert!(quiet(&empty, &policy()), "nothing runs there");
    let calm = loaded("s2", 2, &[20, 30, 25], vec![steady("prj_a", cpu(75, 2), 100)]);
    assert!(quiet(&calm, &policy()));
    let warm = loaded("s3", 2, &[20, 31, 25], vec![steady("prj_a", cpu(76, 2), 100)]);
    assert!(!quiet(&warm, &policy()));
    let mut unknown = calm;
    unknown.load.cpus = None;
    assert!(!quiet(&unknown, &policy()), "its apps' load is not known");
    let draining = PoolServer { state: PoolState::Draining, ..empty };
    assert!(!quiet(&draining, &policy()));
}
