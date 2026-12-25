use super::*;

fn home() -> Asked {
    Asked::of("GET", "/")
}

const TWO: u64 = 29_413_440 * MINUTE_MS;

fn for_app(body: Body) -> Response {
    let mut response = Response::new(body);
    response.extensions_mut().insert(ForApp("prj_a/rev_1".to_owned()));
    response
}

#[tokio::test]
async fn counts_a_streamed_body_as_it_is_sent_and_leaves_a_known_length_as_it_is() {
    use axum::body::Bytes;
    use tower::ServiceExt;
    let dir = weft_testkit::TempDir::new("meter");
    let clock = weft_adapter_fakes::ManualClock::at(TWO);
    let state = Arc::new(RouterState::new(dir.path()).with_clock(clock));
    let app = axum::Router::new()
        .route("/whole", axum::routing::get(|| async { for_app(Body::from("12345")) }))
        .route(
            "/streamed",
            axum::routing::get(|| async {
                for_app(Body::new(http_body_util::Full::new(Bytes::from("abc")).map_frame(|frame| frame)))
            }),
        )
        .route("/other", axum::routing::get(|| async { "not an app's" }))
        .layer(axum::middleware::from_fn_with_state(Arc::clone(&state), measure));
    for (path, length) in [("/whole", Some(5)), ("/streamed", None), ("/other", Some(12))] {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.body().size_hint().exact(), length, "{path}");
        response.into_body().collect().await.unwrap();
    }
    let [minute] = state.meter.report(TWO).try_into().unwrap();
    assert_eq!((minute.totals.requests, minute.totals.bytes_out), (2, 8));
}

#[test]
fn counts_each_answer_in_its_minute_by_status_class_with_its_latency_and_bytes() {
    let meter = Meter::default();
    for (status, micros) in [(200, 1_000), (200, 3_000), (304, 500), (404, 800), (502, 30_000_000)] {
        let minute = meter.answered("prj_a/rev_1", &home(), TWO + 12_000, status, micros);
        meter.sent("prj_a/rev_1", minute, "/", 100);
    }
    meter.answered("prj_a/rev_1", &home(), TWO + MINUTE_MS + 5, 101, 40);
    let report = meter.report(TWO + MINUTE_MS + 10);
    assert_eq!(report.len(), 2);
    let first = report[0].totals;
    assert_eq!((report[0].app.as_str(), report[0].minute), ("prj_a/rev_1", TWO));
    assert_eq!(
        (first.requests, first.ok, first.redirects, first.client_errors, first.server_errors),
        (5, 2, 1, 1, 1)
    );
    assert_eq!(first.bytes_out, 500);
    assert!((960..=1_040).contains(&first.p50_us), "{}", first.p50_us);
    assert!(first.p95_us > 29_000_000, "{}", first.p95_us);
    assert_eq!((report[1].minute, report[1].totals.ok, report[1].totals.p50_us), (TWO + MINUTE_MS, 1, 40));
    assert_eq!(report[1].totals.cpu_ms, None, "the router cannot tell what an app used");
}

#[test]
fn keeps_apps_apart_and_reports_the_minute_in_progress_and_four_before_it() {
    let meter = Meter::default();
    for minute in 0..7 {
        meter.answered("prj_a/rev_1", &home(), TWO + minute * MINUTE_MS, 200, 1);
    }
    meter.answered("prj_b/rev_9", &home(), TWO + 6 * MINUTE_MS, 200, 1);
    let report = meter.report(TWO + 6 * MINUTE_MS + 59_999);
    let seen: Vec<(u64, &str)> =
        report.iter().map(|m| ((m.minute - TWO) / MINUTE_MS, m.app.as_str())).collect();
    assert_eq!(
        seen,
        [
            (2, "prj_a/rev_1"),
            (3, "prj_a/rev_1"),
            (4, "prj_a/rev_1"),
            (5, "prj_a/rev_1"),
            (6, "prj_a/rev_1"),
            (6, "prj_b/rev_9")
        ]
    );
    meter.sent("prj_a/rev_1", TWO, "/", 1_000);
    assert!(
        meter.report(TWO + 6 * MINUTE_MS).iter().all(|m| m.totals.bytes_out == 0),
        "a minute before the last five is in no report, whatever it counts later"
    );
}

#[test]
fn counts_each_route_with_ids_made_one_and_keeps_the_slowest_requests() {
    let meter = Meter::default();
    for (path, micros) in [("/orders/1234", 900), ("/orders/98", 4_000), ("/", 50), ("/orders/7", 20_000)] {
        let asked = Asked::of("GET", path);
        let minute = meter.answered("prj_a/rev_1", &asked, TWO, 200, micros);
        meter.sent("prj_a/rev_1", minute, &asked.route, 10);
    }
    let [(project, kept)] = meter.ended(TWO + 2 * MINUTE_MS).try_into().unwrap();
    assert_eq!((project.as_str(), kept.revision.as_str(), kept.minute), ("prj_a", "rev_1", TWO));
    let routes: Vec<(&str, u64, u64)> = kept
        .routes
        .iter()
        .map(|r| (r.route.as_str(), r.counted.totals.requests, r.counted.totals.bytes_out))
        .collect();
    assert_eq!(routes, [("/orders/:id", 3, 30), ("/", 1, 10)]);
    let slowest: Vec<(&str, u64)> = kept.slowest.iter().map(|r| (r.path.as_str(), r.micros)).collect();
    assert_eq!(slowest[..2], [("/orders/7", 20_000), ("/orders/98", 4_000)]);
    assert_eq!(kept.slowest[0].deployment, "rev_1");
}

#[test]
fn hands_a_minute_over_once_it_has_been_over_for_a_minute_and_only_once() {
    let meter = Meter::default();
    meter.answered("prj_a/rev_1", &home(), TWO + 5, 200, 1);
    meter.answered("prj_b/rev_2", &home(), TWO + 5, 200, 1);
    assert!(meter.ended(TWO + MINUTE_MS + 59_999).is_empty(), "a long answer may still be sending");
    assert_eq!(meter.unkept("prj_a").len(), 1);
    assert_eq!(meter.ended(TWO + 2 * MINUTE_MS).len(), 2);
    assert!(meter.ended(TWO + 3 * MINUTE_MS).is_empty());
    assert!(meter.unkept("prj_a").is_empty(), "what was handed over is read from where it was kept");
    assert_eq!(meter.report(TWO + 2 * MINUTE_MS).len(), 2, "the agent's report still carries it");
}

#[test]
fn counts_routes_past_a_hundred_in_a_minute_as_other() {
    let meter = Meter::default();
    for n in 0..150 {
        meter.answered("prj_a/rev_1", &Asked::of("GET", &format!("/page-{n}")), TWO, 200, 1);
    }
    let [(_, kept)] = meter.ended(TWO + 2 * MINUTE_MS).try_into().unwrap();
    assert_eq!(kept.routes.len(), 21, "20 routes and the rest");
    let other = kept.routes.iter().find(|r| r.route == OTHER_ROUTES).unwrap();
    assert_eq!(other.counted.totals.requests, 130);
    assert_eq!(kept.all.totals.requests, 150);
}

/// A visitor writes the method and the path of every request a minute keeps, each as long as a request's head may be.
#[test]
fn a_minute_takes_no_more_room_for_what_a_visitor_writes_in_it() {
    let meter = Meter::default();
    let (method, path) = ("M".repeat(40_000), format!("/{}", "p/".repeat(1_000)));
    for n in 0..120 {
        meter.answered("prj_a/rev_1", &Asked::of(&method, &format!("/page-{n}{path}")), TWO, 403, n);
    }
    let [(_, kept)] = meter.ended(TWO + 2 * MINUTE_MS).try_into().unwrap();
    assert_eq!((kept.slowest.len(), kept.slowest[0].method.as_str()), (5, "MMMMMMMMMMMMMMMMMMMM\u{2026}"));
    let line = serde_json::to_string(&kept).unwrap();
    assert!(line.len() < 32 * 1024, "{} bytes a minute", line.len());
    assert_eq!(Asked::of("VERSION-CONTROL", "/").method, "VERSION-CONTROL", "a method there is, whole");
}

/// A router started again (an update, a new certificate) counts every minute from nothing, and the control plane
/// keeps the last count the agent sends (decision 0054): its reports carry on from what the router before it last
/// reported, so neither the minutes before nor the one in progress lose what was counted.
#[test]
fn reports_what_the_router_before_it_counted_in_each_minute_with_its_own() {
    let dir = weft_testkit::TempDir::new("meter-restart");
    let clock = Arc::new(weft_adapter_fakes::ManualClock::at(TWO + 30_000));
    let first = RouterState::new(dir.path()).with_clock(Arc::clone(&clock));
    for at in [TWO - 3 * MINUTE_MS, TWO - 6 * MINUTE_MS, TWO + 10_000, TWO + 20_000] {
        first.meter.answered("prj_a/rev_1", &home(), at, 200, 900);
    }
    first.report_load(TWO + 30_000).unwrap();
    drop(first);
    let second = RouterState::new(dir.path()).with_clock(Arc::clone(&clock));
    second.meter.answered("prj_a/rev_1", &home(), TWO + 40_000, 500, 3_000);
    second.meter.answered("prj_b/rev_2", &home(), TWO + 40_000, 200, 100);
    let seen = |report: Vec<RouterMinute>| {
        // Minutes after 13:54, so 14:00 is 6.
        let minutes =
            report.into_iter().map(|m| (m.app, (m.minute + 6 * MINUTE_MS - TWO) / MINUTE_MS, m.totals));
        minutes.map(|(app, minute, t)| (app, minute, t.requests, t.server_errors)).collect::<Vec<_>>()
    };
    assert_eq!(
        seen(second.meter.report(TWO + 45_000)),
        [
            ("prj_a/rev_1".to_owned(), 3, 1, 0),
            ("prj_a/rev_1".to_owned(), 6, 3, 1),
            ("prj_b/rev_2".to_owned(), 6, 1, 0)
        ],
        "a minute more than four before the one in progress is forgotten, as it was"
    );
    second.report_load(TWO + 45_000).unwrap();
    drop(second);
    let third = RouterState::new(dir.path()).with_clock(clock);
    third.meter.answered("prj_a/rev_1", &home(), TWO + 50_000, 200, 900);
    assert_eq!(seen(third.meter.report(TWO + 50_000))[1], ("prj_a/rev_1".to_owned(), 6, 4, 1), "and so on");
    assert_eq!(third.meter.report(TWO + 4 * MINUTE_MS).len(), 2, "until the window moves past them");
}

#[test]
fn a_read_beside_its_minutes_being_kept_finds_every_answer_in_memory_or_in_a_file() {
    // Kept between a hand-over and the write of its file, a minute was in neither place, and a read then found
    // nothing: a features run read "Nothing counted" from a server whose report loop kept the minute beside it.
    use std::sync::atomic::{AtomicBool, Ordering};
    let project = weft_domain::ProjectId::parse("prj_a").unwrap();
    let later = TWO + 3 * 24 * 60 * MINUTE_MS;
    let mut missed = Vec::new();
    // ast-grep-ignore: test-wait-counted-in-looks -- rounds, each with a new meter: the sleep only sets when it keeps.
    for round in 0..50 {
        let dir = weft_testkit::TempDir::new("kept-beside");
        let meter = Arc::new(Meter::after(Vec::new()));
        for _ in 0..4 {
            meter.answered("prj_a/rev_1", &home(), TWO, 200, 10);
        }
        let done = Arc::new(AtomicBool::new(false));
        let keeper = {
            let (meter, done, data) = (Arc::clone(&meter), Arc::clone(&done), dir.path().to_path_buf());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1));
                meter.keep_ended(&data, later).unwrap();
                done.store(true, Ordering::SeqCst);
            })
        };
        while !done.load(Ordering::SeqCst) {
            let seen: u64 =
                meter.read_kept(dir.path(), &project, TWO).iter().map(|m| m.all.totals.requests).sum();
            if seen != 4 {
                missed.push((round, seen));
            }
        }
        keeper.join().unwrap();
    }
    let first: Vec<_> = missed.iter().take(5).collect();
    assert!(
        missed.is_empty(),
        "{} reads found other than the 4 answers, first (round, seen): {first:?}",
        missed.len()
    );
}

#[test]
fn never_forgets_a_minute_it_has_not_kept_however_late_its_report_reads_the_clock() {
    // A load report keeps the minutes that are over, then reads the clock again for the agent's report, which carries
    // the last five: a clock that moved on between the two had the report forget a minute never kept, and a features
    // run whose three days passed there read "Nothing counted" from the server.
    let dir = weft_testkit::TempDir::new("never-kept");
    let project = weft_domain::ProjectId::parse("prj_a").unwrap();
    let read = |meter: &Meter| -> u64 {
        meter.read_kept(dir.path(), &project, TWO).iter().map(|m| m.all.totals.requests).sum()
    };
    let meter = Meter::after(Vec::new());
    for _ in 0..4 {
        meter.answered("prj_a/rev_1", &home(), TWO, 200, 10);
    }
    let later = TWO + 3 * 24 * 60 * MINUTE_MS;
    meter.keep_ended(dir.path(), TWO + MINUTE_MS).unwrap();
    assert!(meter.report(later).is_empty(), "the agent's report carries the last five minutes alone");
    assert_eq!(read(&meter), 4, "read from memory, still to be kept");
    meter.keep_ended(dir.path(), later).unwrap();
    assert_eq!(read(&meter), 4, "read from its file");
}

/// Each of a project's requests in its files, by the minute they were counted in.
fn in_files(dir: &Path, project: &str) -> Vec<(u64, u64)> {
    let project = weft_domain::ProjectId::parse(project).unwrap();
    let kept = crate::kept_metrics::read(dir, &project, 0);
    kept.iter().map(|m| ((m.minute - TWO) / MINUTE_MS, m.all.totals.requests)).collect()
}

/// What was handed over to be written was marked kept before it was: one folder that took no file, or a disk full for
/// a moment, lost that minute of every project after it.
#[test]
fn a_minute_that_cannot_be_written_is_written_later_and_keeps_no_other_projects_from_its_file() {
    let dir = weft_testkit::TempDir::new("metrics-unwritten");
    let meter = Meter::after(Vec::new());
    for app in ["prj_a/rev_1", "prj_b/rev_2"] {
        meter.answered(app, &home(), TWO, 200, 10);
        meter.answered(app, &home(), TWO + MINUTE_MS, 200, 10);
    }
    let day = TWO - TWO % (24 * 60 * MINUTE_MS);
    let in_the_way = dir.path().join(format!("metrics/prj_a/{day}.jsonl"));
    std::fs::create_dir_all(&in_the_way).unwrap();
    let why = meter.keep_ended(dir.path(), TWO + 2 * MINUTE_MS).unwrap_err();
    assert!(why.to_string().contains("prj_a"), "{why}");
    assert_eq!(in_files(dir.path(), "prj_b"), [(0, 1)], "another project's minute has its own file");
    let project = weft_domain::ProjectId::parse("prj_a").unwrap();
    assert_eq!(meter.read_kept(dir.path(), &project, 0).len(), 2, "read from memory until it is written");

    std::fs::remove_dir(&in_the_way).unwrap();
    meter.keep_ended(dir.path(), TWO + 2 * MINUTE_MS + 1_000).unwrap();
    assert!(in_files(dir.path(), "prj_a").is_empty(), "tried once a minute, not once a second");
    meter.keep_ended(dir.path(), TWO + 3 * MINUTE_MS).unwrap();
    assert_eq!(in_files(dir.path(), "prj_a"), [(0, 1), (1, 1)], "each once");
    assert_eq!(in_files(dir.path(), "prj_b"), [(0, 1), (1, 1)]);
}

/// Holding on to what the disk does not take is held to a quarter of an hour: the router's memory is not the disk.
#[test]
fn lets_go_of_the_oldest_minutes_of_a_disk_that_takes_nothing() {
    let dir = weft_testkit::TempDir::new("metrics-full");
    std::fs::write(dir.path().join("metrics"), "in the way").unwrap();
    let meter = Meter::after(Vec::new());
    for minute in 0..20 {
        let now = TWO + minute * MINUTE_MS;
        meter.answered("prj_a/rev_1", &home(), now, 200, 10);
        let kept = meter.keep_ended(dir.path(), now);
        assert_eq!(kept.is_err(), minute >= 2, "{kept:?}");
        assert_eq!(kept.is_err_and(|why| why.to_string().contains("are lost")), minute >= 15);
    }
    std::fs::remove_file(dir.path().join("metrics")).unwrap();
    meter.keep_all(dir.path(), TWO + 20 * MINUTE_MS).unwrap();
    let minutes: Vec<u64> = in_files(dir.path(), "prj_a").iter().map(|(minute, _)| *minute).collect();
    assert_eq!(minutes, (5..20).collect::<Vec<u64>>(), "the last quarter of an hour");
}
