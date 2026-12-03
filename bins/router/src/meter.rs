//! Each app's minutes, as the router answers them (decision 0054): every answer for a build's host is counted
//! in the minute its head was ready, by status class, with how long that took, and the bytes of its body as
//! they are sent. The load report beside the agent carries the minute in progress and the four before it, so
//! an agent that missed a turn still sends each minute whole.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use axum::body::{Body, HttpBody as _};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use http_body_util::BodyExt;
use weft_contracts::RouterMinute;
use weft_domain::{Latencies, MinuteTotals};

use crate::state::RouterState;

const MINUTE_MS: u64 = 60_000;

/// How many minutes before the one in progress a report carries.
const MINUTES_BEFORE: u64 = 4;

/// Which app an answer is for (`<project>/<revision>`), set on the response by whatever answered for it.
#[derive(Debug, Clone)]
pub(crate) struct ForApp(pub(crate) String);

#[derive(Debug, Default)]
struct Minute {
    totals: MinuteTotals,
    latencies: Latencies,
}

#[derive(Debug, Default)]
pub(crate) struct Meter {
    /// By minute (its start, in milliseconds since the epoch), then app.
    minutes: Mutex<BTreeMap<(u64, String), Minute>>,
}

impl Meter {
    fn minutes(&self) -> MutexGuard<'_, BTreeMap<(u64, String), Minute>> {
        self.minutes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts an answer for `app` with `status`, its head ready at `at_ms`, `micros` after the request came
    /// in. Returns the minute it was counted in, for its body's bytes.
    pub(crate) fn answered(&self, app: &str, at_ms: u64, status: u16, micros: u64) -> u64 {
        let minute = at_ms - at_ms % MINUTE_MS;
        let mut minutes = self.minutes();
        let counted = minutes.entry((minute, app.to_owned())).or_default();
        counted.totals.count(status);
        counted.latencies.record(micros);
        counted.totals.p50_us = counted.latencies.quantile(50);
        counted.totals.p95_us = counted.latencies.quantile(95);
        minute
    }

    /// Adds `bytes` of an answer's body to the minute its head was counted in, if that minute is still kept.
    pub(crate) fn sent(&self, app: &str, minute: u64, bytes: u64) {
        if let Some(counted) = self.minutes().get_mut(&(minute, app.to_owned())) {
            counted.totals.bytes_out = counted.totals.bytes_out.saturating_add(bytes);
        }
    }

    /// The minute in progress at `now_ms` and the four before it, by app; older minutes are forgotten.
    pub(crate) fn report(&self, now_ms: u64) -> Vec<RouterMinute> {
        let oldest = (now_ms - now_ms % MINUTE_MS).saturating_sub(MINUTES_BEFORE * MINUTE_MS);
        let mut minutes = self.minutes();
        minutes.retain(|(minute, _), _| *minute >= oldest);
        let report = minutes.iter().map(|((minute, app), counted)| RouterMinute {
            app: app.clone(),
            minute: *minute,
            totals: counted.totals,
        });
        report.collect()
    }
}

/// Counts every answer that says which app it is for: its status and how long its head took now, and its
/// body's bytes: its length when known, else as they are sent.
pub(crate) async fn measure(State(state): State<Arc<RouterState>>, request: Request, next: Next) -> Response {
    let started = Instant::now();
    let response = next.run(request).await;
    let Some(ForApp(app)) = response.extensions().get::<ForApp>().cloned() else {
        return response;
    };
    let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    let meter = Arc::clone(&state.meter);
    let minute = meter.answered(&app, state.clock.now().as_millis(), response.status().as_u16(), micros);
    // A body whose length is known is counted whole now and sent as it is: wrapping it would lose its length,
    // and the answer its Content-Length.
    if let Some(bytes) = response.body().size_hint().exact() {
        meter.sent(&app, minute, bytes);
        return response;
    }
    response.map(|body| {
        Body::new(body.map_frame(move |frame| {
            if let Some(data) = frame.data_ref() {
                meter.sent(&app, minute, u64::try_from(data.len()).unwrap_or(u64::MAX));
            }
            frame
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let minute = meter.answered("prj_a/rev_1", TWO + 12_000, status, micros);
            meter.sent("prj_a/rev_1", minute, 100);
        }
        meter.answered("prj_a/rev_1", TWO + MINUTE_MS + 5, 101, 40);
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
        assert_eq!(
            (report[1].minute, report[1].totals.ok, report[1].totals.p50_us),
            (TWO + MINUTE_MS, 1, 40)
        );
        assert_eq!(report[1].totals.cpu_ms, None, "the router cannot tell what an app used");
    }

    #[test]
    fn keeps_apps_apart_and_reports_the_minute_in_progress_and_four_before_it() {
        let meter = Meter::default();
        for minute in 0..7 {
            meter.answered("prj_a/rev_1", TWO + minute * MINUTE_MS, 200, 1);
        }
        meter.answered("prj_b/rev_9", TWO + 6 * MINUTE_MS, 200, 1);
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
        meter.sent("prj_a/rev_1", TWO, 1_000);
        assert!(
            meter.report(TWO + 6 * MINUTE_MS).iter().all(|m| m.totals.bytes_out == 0),
            "a forgotten minute stays forgotten"
        );
    }
}
