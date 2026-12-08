//! The time a command says things happened by: the wall clock, or the time a test runs it at.

use std::cell::Cell;

thread_local! {
    /// The time [`at`] runs a command as, on the thread it runs it on.
    static NOW: Cell<Option<u64>> = const { Cell::new(None) };
}

/// `run`, with [`now_millis`] answering `now_ms` on this thread until it returns, however it ends.
pub(crate) fn at<T>(now_ms: u64, run: impl FnOnce() -> T) -> T {
    /// Puts the clock back however the command ends, so a thread used again runs on the wall clock.
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(None);
        }
    }
    NOW.set(Some(now_ms));
    let _back = Back;
    run()
}

/// Milliseconds since the epoch: the time [`at`] gave this thread, or else the wall clock.
pub(crate) fn now_millis() -> u64 {
    if let Some(now) = NOW.get() {
        return now;
    }
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
