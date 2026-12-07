use super::*;

fn totals(requests: u64, server_errors: u64, p95_us: u64) -> MinuteTotals {
    MinuteTotals {
        requests,
        ok: requests - server_errors,
        server_errors,
        p50_us: p95_us / 2,
        p95_us,
        bytes_out: requests * 100,
        ..MinuteTotals::default()
    }
}

fn slow(at: u64, micros: u64) -> SlowRequest {
    SlowRequest {
        at,
        deployment: "rev_1".to_owned(),
        method: "GET".to_owned(),
        path: format!("/at/{at}"),
        status: 200,
        micros,
    }
}

#[test]
fn draws_a_period_with_no_more_than_360_points() {
    assert_eq!(metrics_step(60), 60_000);
    assert_eq!(metrics_step(360), 60_000);
    assert_eq!(metrics_step(361), 5 * 60_000);
    assert_eq!(metrics_step(1_440), 5 * 60_000);
    assert_eq!(metrics_step(7 * 1_440), 60 * 60_000);
    assert_eq!(metrics_step(LONGEST_METRICS_MINUTES), 60 * 60_000);
    assert!(LONGEST_METRICS_MINUTES.div_ceil(metrics_step(LONGEST_METRICS_MINUTES) / 60_000) <= 360);
}

#[test]
fn two_servers_answers_add_up_point_by_point_and_route_by_route() {
    let one = FullMetrics {
        from: 1_000,
        to: 61_000,
        step: 60_000,
        points: vec![MetricsPoint { at: 0, totals: totals(5, 1, 900) }],
        routes: vec![RouteTotals { route: "/orders/:id".to_owned(), totals: totals(5, 1, 900) }],
        slowest: vec![slow(10, 900), slow(11, 100)],
    };
    let two = FullMetrics {
        from: 2_000,
        to: 62_000,
        step: 60_000,
        points: vec![
            MetricsPoint { at: 0, totals: totals(3, 0, 2_000) },
            MetricsPoint { at: 60_000, totals: totals(1, 0, 50) },
        ],
        routes: vec![
            RouteTotals { route: "/".to_owned(), totals: totals(1, 0, 50) },
            RouteTotals { route: "/orders/:id".to_owned(), totals: totals(3, 0, 2_000) },
        ],
        slowest: vec![slow(20, 2_000)],
    };
    let both = one.plus(two);
    assert_eq!((both.from, both.to, both.step), (1_000, 62_000, 60_000));
    let points: Vec<(u64, u64, u64)> =
        both.points.iter().map(|p| (p.at, p.totals.requests, p.totals.p95_us)).collect();
    assert_eq!(points, [(0, 8, 2_000), (60_000, 1, 50)]);
    let routes: Vec<(&str, u64)> =
        both.routes.iter().map(|r| (r.route.as_str(), r.totals.requests)).collect();
    assert_eq!(routes, [("/orders/:id", 8), ("/", 1)]);
    let slowest: Vec<u64> = both.slowest.iter().map(|r| r.micros).collect();
    assert_eq!(slowest, [2_000, 900, 100]);
    let all = both.totals();
    assert_eq!((all.requests, all.server_errors, all.bytes_out), (9, 1, 900));
}

#[test]
fn names_no_more_routes_or_requests_than_one_answer_does() {
    let many = |offset: u64| FullMetrics {
        routes: (0..40)
            .map(|n| RouteTotals { route: format!("/r{}", n + offset), totals: totals(n + 1, 0, 1) })
            .collect(),
        slowest: (0..15).map(|n| slow(n + offset, n + offset)).collect(),
        ..FullMetrics::default()
    };
    let both = many(0).plus(many(100));
    assert_eq!(both.routes.len(), BUSIEST_ROUTES);
    assert_eq!(both.routes[0].totals.requests, 40);
    assert_eq!(both.slowest.len(), SLOWEST_REQUESTS);
    assert_eq!(both.slowest[0].micros, 114);
}
