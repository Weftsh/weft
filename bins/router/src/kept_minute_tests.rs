use super::*;

const MINUTE: u64 = 60_000;

fn minute(at: u64, revision: &str, routes: &[(&str, u64, u64)]) -> KeptMinute {
    let mut all = Counted::default();
    let mut counted = BTreeMap::new();
    let mut slowest = Vec::new();
    for (route, requests, micros) in routes {
        for _ in 0..*requests {
            all.count(200, *micros);
            counted.entry((*route).to_owned()).or_insert_with(Counted::default).count(200, *micros);
            let path = (*route).to_owned();
            let request = SlowRequest {
                at,
                deployment: revision.to_owned(),
                method: "GET".to_owned(),
                path,
                status: 200,
                micros: *micros,
            };
            note_slow(&mut slowest, request);
        }
    }
    KeptMinute::of(at, revision, &all, &counted, &slowest)
}

#[test]
fn adds_a_period_up_a_point_per_step_with_quantiles_read_from_every_latency() {
    let minutes = vec![
        minute(0, "rev_1", &[("/", 9, 1_000)]),
        minute(MINUTE, "rev_1", &[("/", 1, 50_000)]),
        minute(MINUTE, "rev_2", &[("/api", 2, 3_000)]),
        minute(6 * MINUTE, "rev_2", &[("/api", 1, 2_000)]),
    ];
    let full = full(minutes, 0, 10 * MINUTE, 5 * MINUTE);
    let points: Vec<(u64, u64)> = full.points.iter().map(|p| (p.at, p.totals.requests)).collect();
    assert_eq!(points, [(0, 12), (5 * MINUTE, 1)]);
    let first = full.points[0].totals;
    assert!((960..=1_040).contains(&first.p50_us), "the median of all twelve: {}", first.p50_us);
    assert!(first.p95_us > 40_000, "{}", first.p95_us);
    let routes: Vec<(&str, u64)> =
        full.routes.iter().map(|r| (r.route.as_str(), r.totals.requests)).collect();
    assert_eq!(routes, [("/", 10), ("/api", 3)]);
    assert_eq!(full.slowest[0].micros, 50_000);
}

#[test]
fn leaves_out_minutes_outside_the_period() {
    let minutes = vec![minute(0, "rev_1", &[("/", 1, 1)]), minute(10 * MINUTE, "rev_1", &[("/", 2, 1)])];
    let full = full(minutes, MINUTE, 9 * MINUTE, MINUTE);
    assert!(full.points.is_empty() && full.routes.is_empty() && full.slowest.is_empty(), "{full:?}");
}

#[test]
fn reads_back_what_it_writes() {
    let kept = minute(MINUTE, "rev_1", &[("/orders/:id", 3, 900), ("/", 1, 40)]);
    let line = serde_json::to_string(&kept).unwrap();
    assert_eq!(serde_json::from_str::<KeptMinute>(&line).unwrap(), kept);
}

#[test]
fn keeps_five_slowest_a_minute() {
    let mut slowest = Vec::new();
    for micros in [5, 1, 9, 7, 3, 8, 2] {
        let request = SlowRequest {
            at: 0,
            deployment: String::new(),
            method: "GET".to_owned(),
            path: "/".to_owned(),
            status: 200,
            micros,
        };
        note_slow(&mut slowest, request);
    }
    assert_eq!(slowest.iter().map(|r| r.micros).collect::<Vec<_>>(), [9, 8, 7, 5, 3]);
}
