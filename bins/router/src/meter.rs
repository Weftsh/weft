//! Each app's minutes, as the router answers them (decision 0054): every answer for a build's host is counted
//! in the minute its head was ready, by status class, with how long that took, and the bytes of its body as
//! they are sent. The load report beside the agent carries the minute in progress and the four before it, so
//! an agent that missed a turn still sends each minute whole. Each minute also counts its routes and its slowest
//! requests, and is handed over to be kept on the server once it has been over for a minute (decision 0099).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use axum::body::{Body, HttpBody as _};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use http_body_util::BodyExt;
use weft_contracts::{RouterMinute, SlowRequest};
use weft_domain::{MinuteTotals, OTHER_ROUTES, ProjectId, metric_route, shortened};

use crate::kept_minute::{Counted, KeptMinute, note_slow};
use crate::state::RouterState;

const MINUTE_MS: u64 = 60_000;

/// How many minutes before the one in progress a report carries.
const MINUTES_BEFORE: u64 = 4;

/// How long a minute the server's disk will not take is held in memory for it: past that the oldest are let go.
const HELD_FOR: u64 = 15 * MINUTE_MS;

/// How many routes a minute counts apart; the rest are counted as `(other)`.
const MOST_ROUTES: usize = 100;

/// The longest path a slow request is kept with.
const LONGEST_PATH: usize = 200;

/// The longest method a slow request is kept with: longer than any registered one.
const LONGEST_METHOD: usize = 20;

/// Which app an answer is for (`<project>/<revision>`), set on the response by whatever answered for it.
#[derive(Debug, Clone)]
pub(crate) struct ForApp(pub(crate) String);

/// What was asked: its method, its path (never its query) and the route it is counted under, each cut to what is worth
/// keeping, as a visitor writes all three.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) route: String,
}

impl Asked {
    pub(crate) fn of(method: &str, path: &str) -> Self {
        // A method may be any word a request's head has room for, some 400 KB of it, and five a minute are kept.
        Self {
            method: shortened(method, LONGEST_METHOD),
            path: shortened(path, LONGEST_PATH),
            route: metric_route(path),
        }
    }
}

#[derive(Debug, Default)]
struct Minute {
    all: Counted,
    routes: BTreeMap<String, Counted>,
    slowest: Vec<SlowRequest>,
    /// Handed over to be kept on the server.
    kept: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Meter {
    /// By minute (its start, in milliseconds since the epoch), then app.
    minutes: Mutex<BTreeMap<(u64, String), Minute>>,
    /// What the router before this one counted, as its last load report said.
    before: Mutex<Vec<RouterMinute>>,
    /// What marks the minutes this meter keeps (`KeptMinute::by`), never 0 once it has a router before it.
    mark: u64,
    /// Held from a minute's hand-over to its line in its file, and across a read of memory and files: a minute
    /// handed over is out of memory's unkept ones before its line is written, so a read between the two found it in
    /// neither place. In it, the minute in which the last write that failed was tried: the next is tried in the one
    /// after, as the disk is asked once a second.
    keeping: Mutex<Option<u64>>,
}

impl Meter {
    /// A meter that carries on from what the router before it counted in each minute (`before`, its last report):
    /// a router started again counts from nothing, and the control plane keeps the last count the agent sends
    /// (decision 0054), so without it a minute would lose every request counted before the restart.
    pub(crate) fn after(before: Vec<RouterMinute>) -> Self {
        Self {
            minutes: Mutex::default(),
            before: Mutex::new(before),
            mark: mark(),
            keeping: Mutex::default(),
        }
    }

    /// Carries on from `before` in place of what it carried on from: a router that took over from another while it
    /// still served reads that one's last report once it is written (decision 0115).
    pub(crate) fn carry_on(&self, before: Vec<RouterMinute>) {
        *self.before.lock().unwrap_or_else(PoisonError::into_inner) = before;
    }

    fn minutes(&self) -> MutexGuard<'_, BTreeMap<(u64, String), Minute>> {
        self.minutes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts an answer to `asked` for `app` with `status`, its head ready at `at_ms`, `micros` after the request
    /// came in. Returns the minute it was counted in, for its body's bytes.
    pub(crate) fn answered(&self, app: &str, asked: &Asked, at_ms: u64, status: u16, micros: u64) -> u64 {
        let minute = at_ms - at_ms % MINUTE_MS;
        let mut minutes = self.minutes();
        let counted = minutes.entry((minute, app.to_owned())).or_default();
        counted.all.count(status, micros);
        let route = if counted.routes.len() < MOST_ROUTES || counted.routes.contains_key(&asked.route) {
            asked.route.clone()
        } else {
            OTHER_ROUTES.to_owned()
        };
        counted.routes.entry(route).or_default().count(status, micros);
        let deployment = app.split_once('/').map_or(app, |(_, revision)| revision).to_owned();
        let (method, path) = (asked.method.clone(), asked.path.clone());
        note_slow(&mut counted.slowest, SlowRequest { at: at_ms, deployment, method, path, status, micros });
        minute
    }

    /// Adds `bytes` of an answer's body to the minute its head was counted in, and to its route, if that minute is
    /// still kept.
    pub(crate) fn sent(&self, app: &str, minute: u64, route: &str, bytes: u64) {
        if let Some(counted) = self.minutes().get_mut(&(minute, app.to_owned())) {
            counted.all.totals.bytes_out = counted.all.totals.bytes_out.saturating_add(bytes);
            let route = if counted.routes.contains_key(route) { route } else { OTHER_ROUTES };
            if let Some(route) = counted.routes.get_mut(route) {
                route.totals.bytes_out = route.totals.bytes_out.saturating_add(bytes);
            }
        }
    }

    /// The minute in progress at `now_ms` and the four before it, by app, with what the router before this one
    /// counted in them; older minutes are forgotten once they are kept, never before: a clock read again after
    /// `keep_ended` may already be past a minute it has not handed over.
    pub(crate) fn report(&self, now_ms: u64) -> Vec<RouterMinute> {
        let oldest = (now_ms - now_ms % MINUTE_MS).saturating_sub(MINUTES_BEFORE * MINUTE_MS);
        let mut minutes = self.minutes();
        minutes.retain(|(minute, _), counted| *minute >= oldest || !counted.kept);
        let mut report: BTreeMap<(u64, String), MinuteTotals> = BTreeMap::new();
        let carried = self.before.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for before in carried.iter().filter(|before| before.minute >= oldest) {
            report.insert((before.minute, before.app.clone()), before.totals);
        }
        for ((minute, app), counted) in minutes.iter().filter(|((minute, _), _)| *minute >= oldest) {
            let totals = report.entry((*minute, app.clone())).or_default();
            *totals = totals.plus(counted.all.totals);
        }
        report.into_iter().map(|((minute, app), totals)| RouterMinute { app, minute, totals }).collect()
    }

    /// Keeps on the server, in `data_dir`, each minute that has been over for a minute at `now_ms` (decision 0099).
    /// What cannot be written is held for the next turn, a minute later.
    pub(crate) fn keep_ended(&self, data_dir: &Path, now_ms: u64) -> std::io::Result<()> {
        let mut failed_in = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        let minute = now_ms / MINUTE_MS;
        if *failed_in == Some(minute) {
            return Ok(());
        }
        let kept = self.keep(data_dir, self.ended(now_ms), now_ms);
        *failed_in = kept.is_err().then_some(minute);
        kept
    }

    /// Keeps on the server, in `data_dir`, every minute not yet kept, the one in progress too: the router is stopping.
    pub(crate) fn keep_all(&self, data_dir: &Path, now_ms: u64) -> std::io::Result<()> {
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        self.keep(data_dir, self.all_unkept(), now_ms)
    }

    /// Writes the minutes handed over, and takes back those the disk did not take, but for those held long enough.
    fn keep(&self, data_dir: &Path, ended: Vec<(String, KeptMinute)>, now_ms: u64) -> std::io::Result<()> {
        let Err(missed) = crate::kept_metrics::keep(data_dir, ended, now_ms) else { return Ok(()) };
        let (held, let_go): (Vec<_>, Vec<_>) =
            missed.minutes.into_iter().partition(|(_, kept)| kept.minute.saturating_add(HELD_FOR) > now_ms);
        let mut minutes = self.minutes();
        for (project, kept) in held {
            let app = if kept.revision.is_empty() { project } else { format!("{project}/{}", kept.revision) };
            if let Some(counted) = minutes.get_mut(&(kept.minute, app)) {
                counted.kept = false;
            }
        }
        if let_go.is_empty() {
            return Err(missed.why);
        }
        let why = format!("{} ({} minutes held for it too long are lost)", missed.why, let_go.len());
        Err(std::io::Error::other(why))
    }

    /// `project`'s minutes from `from_ms`, those kept in `data_dir` and those not yet, with no minute being kept
    /// meanwhile. It reads files: never on a thread that answers requests.
    pub(crate) fn read_kept(&self, data_dir: &Path, project: &ProjectId, from_ms: u64) -> Vec<KeptMinute> {
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        let memory = self.unkept(project.as_str());
        let files = crate::kept_metrics::read(data_dir, project, from_ms);
        crate::kept_metrics::together(files, memory)
    }

    /// Each minute that has been over for a minute at `now_ms` and is not yet kept, by project, now handed over: a
    /// long answer's bytes have had a minute to be counted.
    fn ended(&self, now_ms: u64) -> Vec<(String, KeptMinute)> {
        self.hand_over(|minute| minute.saturating_add(2 * MINUTE_MS) <= now_ms)
    }

    /// Every minute not yet kept, the one in progress too, now handed over: the router is stopping, and the next
    /// one keeps what it counts of the same minute beside it.
    fn all_unkept(&self) -> Vec<(String, KeptMinute)> {
        self.hand_over(|_| true)
    }

    fn hand_over(&self, over: impl Fn(u64) -> bool) -> Vec<(String, KeptMinute)> {
        let mut minutes = self.minutes();
        let ended = minutes.iter_mut().filter(|((minute, _), counted)| !counted.kept && over(*minute));
        ended
            .map(|((minute, app), counted)| {
                counted.kept = true;
                self.kept(*minute, app, counted)
            })
            .collect()
    }

    /// `project`'s minutes not yet kept, as they would be.
    fn unkept(&self, project: &str) -> Vec<KeptMinute> {
        let minutes = self.minutes();
        let of_project = minutes.iter().filter(|((_, app), counted)| {
            !counted.kept && app.split_once('/').is_some_and(|(owner, _)| owner == project)
        });
        of_project.map(|((minute, app), counted)| self.kept(*minute, app, counted).1).collect()
    }

    fn kept(&self, minute: u64, app: &str, counted: &Minute) -> (String, KeptMinute) {
        let (project, revision) = app.split_once('/').unwrap_or((app, ""));
        let mut kept = KeptMinute::of(minute, revision, &counted.all, &counted.routes, &counted.slowest);
        kept.by = self.mark;
        (project.to_owned(), kept)
    }
}

/// A mark no other router on this server had: when this one started, in nanoseconds, and how many meters this
/// process made before.
fn mark() -> u64 {
    static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    u64::try_from(started.as_nanos()).unwrap_or(u64::MAX).wrapping_add(made).max(1)
}

/// Counts every answer that says which app it is for: its status and how long its head took now, and its
/// body's bytes: its length when known, else as they are sent.
pub(crate) async fn measure(State(state): State<Arc<RouterState>>, request: Request, next: Next) -> Response {
    let started = Instant::now();
    let asked = Asked::of(request.method().as_str(), request.uri().path());
    let response = next.run(request).await;
    let Some(ForApp(app)) = response.extensions().get::<ForApp>().cloned() else {
        return response;
    };
    let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    let meter = Arc::clone(&state.meter);
    let minute =
        meter.answered(&app, &asked, state.clock.now().as_millis(), response.status().as_u16(), micros);
    // A body whose length is known is counted whole now and sent as it is: wrapping it would lose its length,
    // and the answer its Content-Length.
    if let Some(bytes) = response.body().size_hint().exact() {
        meter.sent(&app, minute, &asked.route, bytes);
        return response;
    }
    response.map(|body| {
        Body::new(body.map_frame(move |frame| {
            if let Some(data) = frame.data_ref() {
                meter.sent(&app, minute, &asked.route, u64::try_from(data.len()).unwrap_or(u64::MAX));
            }
            frame
        }))
    })
}

#[cfg(test)]
#[path = "meter_tests.rs"]
mod tests;
