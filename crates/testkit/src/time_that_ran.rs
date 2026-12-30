//! The limit of a wait that ends because something never came, in the time that ran. A machine can stand still for a
//! minute, and the clock goes on: a limit read off it alone was over before the thing waited for had run at all.

use std::error::Error;
use std::pin::pin;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant as Real};

use tokio::time::Instant;
use tokio::time::error::Elapsed;

/// How often the process notes that it runs.
const NOTED_EVERY: Duration = Duration::from_millis(100);
/// What counts of the time between two notes. A busy machine is late with a note, but not by this much, and as each halt
/// takes this from a limit, what never comes ends the wait however often the machine stands still.
const COUNTS: Duration = Duration::from_secs(1);

/// The process's own notes, kept from the first limit on by a thread that does nothing else: so a look that holds its
/// thread for five seconds counts as five.
static NOTES: LazyLock<Arc<Notes>> = LazyLock::new(|| {
    let notes = Arc::new(Notes::by(Real::now));
    let kept = Arc::clone(&notes);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(NOTED_EVERY);
            kept.note();
        }
    });
    notes
});

/// When the process was last seen to run, and how long it has stood still. By the real clock, never tokio's: where a test
/// has that one pass at once, each jump would look like a halt.
#[derive(Debug)]
struct Notes {
    /// The last note, and the time stood still before it.
    last: Mutex<(Real, Duration)>,
    now: fn() -> Real,
}

impl Notes {
    fn by(now: fn() -> Real) -> Self {
        Self { last: Mutex::new((now(), Duration::ZERO)), now }
    }

    fn note(&self) {
        let mut last = self.last.lock().unwrap();
        let now = (self.now)();
        *last = (now, last.1 + stood_between(last.0, now));
    }

    /// How long the process has stood still until now. The time since the last note is counted too: a wait may wake from
    /// a halt before the thread that notes it.
    fn stood(&self) -> Duration {
        let last = self.last.lock().unwrap();
        last.1 + stood_between(last.0, (self.now)())
    }
}

fn stood_between(last: Real, now: Real) -> Duration {
    now.saturating_duration_since(last).saturating_sub(COUNTS)
}

/// Whether tokio's clock is the real one. A test's own (`start_paused`) goes on through no halt, so there is none to
/// leave out of it.
fn is_real() -> bool {
    let before = Real::now();
    let told = Instant::now().into_std();
    before <= told && told <= Real::now()
}

/// How long a wait may take, in time that ran. Begun when it is made.
#[derive(Debug)]
pub struct Limit {
    within: Duration,
    since: Since,
    /// Whose notes it goes by, and how long those had stood still when it began.
    notes: Option<(Arc<Notes>, Duration)>,
}

/// When a limit began, on the clock it goes by.
#[derive(Debug)]
enum Since {
    /// Tokio's: the real one, or a test's own.
    Tokios(Instant),
    Real(Real),
}

impl Since {
    fn elapsed(&self) -> Duration {
        match self {
            Self::Tokios(began) => began.elapsed(),
            Self::Real(began) => began.elapsed(),
        }
    }
}

impl Limit {
    pub fn of(within: Duration) -> Self {
        Self::by(is_real().then(|| Arc::clone(&NOTES)), within)
    }

    /// By the real clock, also where a test has one of its own: for a loop that holds its thread or never lets the runtime
    /// rest. That test's clock stands still meanwhile, and a limit on it would never be over.
    pub(crate) fn of_real_time(within: Duration) -> Self {
        Self::since(|| Since::Real(Real::now()), Some(Arc::clone(&NOTES)), within)
    }

    fn by(notes: Option<Arc<Notes>>, within: Duration) -> Self {
        Self::since(|| Since::Tokios(Instant::now()), notes, within)
    }

    fn since(began: impl FnOnce() -> Since, notes: Option<Arc<Notes>>, within: Duration) -> Self {
        // The notes first, here, and last in `ran`: a halt between the two then makes a wait longer, never shorter.
        let notes = notes.map(|notes| (Arc::clone(&notes), notes.stood()));
        Self { within, since: began(), notes }
    }

    /// How long it has run. A halt that comes while this is asked is left out before it is counted, so the next answer
    /// may be a smaller one.
    pub fn ran(&self) -> Duration {
        let passed = self.since.elapsed();
        let stood = self.notes.as_ref().map(|(notes, before)| notes.stood().saturating_sub(*before));
        passed.saturating_sub(stood.unwrap_or_default())
    }

    /// Whether it has run out. Ask before a look, so that one is taken after the limit. Where a test's own clock stands
    /// still (`start_paused`), await tokio's `sleep` between two looks: nothing else lets that clock go on.
    pub fn is_over(&self) -> bool {
        self.ran() >= self.within
    }

    pub fn longer_by(&mut self, more: Duration) {
        self.within += more;
    }

    /// `tokio::time::timeout` for what is left of it: `what` is looked at once more after the limit.
    pub async fn wait_for<T>(&self, what: impl Future<Output = T>) -> Result<T, Elapsed> {
        let mut what = pin!(what);
        loop {
            let left = self.within.saturating_sub(self.ran());
            let ended = tokio::time::timeout(left, what.as_mut()).await;
            if ended.is_ok() || self.is_over() {
                return ended;
            }
        }
    }

    /// `Receiver::recv_timeout` for what is left of it: what came, or whether the limit ran out or the sender is gone.
    /// `from` is looked at once more after the limit.
    pub fn recv<T>(&self, from: &Receiver<T>) -> Result<T, RecvTimeoutError> {
        self.look_within(|left| from.recv_timeout(left))
    }

    /// `look` waits by the real clock. On a clock of the test's own, which stands still meanwhile, it is asked once: the
    /// limit would never be over.
    fn look_within<T>(
        &self,
        mut look: impl FnMut(Duration) -> Result<T, RecvTimeoutError>,
    ) -> Result<T, RecvTimeoutError> {
        loop {
            let ended = look(self.within.saturating_sub(self.ran()));
            let again = matches!(ended, Err(RecvTimeoutError::Timeout)) && self.notes.is_some();
            if !again || self.is_over() {
                return ended;
            }
        }
    }
}

/// What `ask` got within `within`, or why it got nothing: for a call that blocks and has only a clock of its own, such as
/// one of `ureq`. All of it goes in `ask`, the reading of a body too. It holds its thread: `spawn_blocking` in a step that
/// is `async`.
pub fn answered<T: Send + 'static>(
    within: Duration,
    ask: impl FnOnce() -> Result<T, Box<dyn Error + Send + Sync>> + Send + 'static,
) -> Result<T, String> {
    let asked = Asked::under(Limit::of_real_time(within), ask);
    loop {
        if let Some(got) = asked.look() {
            return got?.map_err(|error| error.to_string());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A call on a thread that nobody waits for, so one that never ends holds up neither its step nor the end of the run.
#[derive(Debug)]
struct Asked<T> {
    limit: Limit,
    came: Receiver<T>,
}

impl<T: Send + 'static> Asked<T> {
    fn under(limit: Limit, ask: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tell, came) = channel();
        std::thread::spawn(move || tell.send(ask()));
        Self { limit, came }
    }

    /// What it got, or why nothing will come of it; `None` while something still may.
    fn look(&self) -> Option<Result<T, String>> {
        let last = self.limit.is_over();
        match self.came.try_recv() {
            Ok(got) => Some(Ok(got)),
            Err(TryRecvError::Disconnected) => Some(Err("the call panicked".to_owned())),
            Err(TryRecvError::Empty) => last.then(|| Err(format!("no answer in {:?}", self.limit.within))),
        }
    }
}

#[cfg(test)]
#[path = "time_that_ran_tests.rs"]
mod tests;
