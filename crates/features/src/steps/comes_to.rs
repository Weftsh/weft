//! The wait of a step for what a server's agent does on a thread of its own, such as sending to the team's bucket.

use std::fmt::Debug;
use std::time::Duration;

use tokio::time::Instant;

/// Looks until `holds` says that what `look` sees is what the step waits for. When `limit` has passed without it the step
/// fails, saying what `look` saw last at `place`: a limit no busy machine needs, as one that finds it sooner goes on.
pub(super) async fn comes_to<T: Debug>(
    limit: Duration,
    place: &str,
    look: impl AsyncFn() -> T,
    holds: impl Fn(&T) -> bool,
) {
    let deadline = Instant::now() + limit;
    loop {
        // Judged before the look, so that however long this thread was held up, one look is taken after the limit.
        let last = Instant::now() >= deadline;
        let seen = look().await;
        if holds(&seen) {
            return;
        }
        assert!(!last, "{place} never came to hold what was looked for, in {limit:?}: it lists {seen:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
#[path = "comes_to_tests.rs"]
mod tests;
