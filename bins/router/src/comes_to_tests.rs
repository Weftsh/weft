//! The wait of a test for what the router does on a task or a thread of its own, such as keeping a page behind the answer
//! a visitor was given.

use std::fmt::Debug;
use std::time::Duration;

use tokio::time::Instant;

/// How long the router may take over anything a test waits for: far longer than it does on any busy machine.
pub(crate) const DONE_WITHIN: Duration = Duration::from_secs(60);

/// Looks until `holds` says that what `look` sees is what the test waits for, and gives that. When `limit` has passed
/// without it the test fails, saying what `look` saw last at `place`.
pub(crate) async fn comes_to<T: Debug>(
    limit: Duration,
    place: &str,
    look: impl AsyncFn() -> T,
    holds: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + limit;
    loop {
        // Judged before the look, so that however long this thread was held up, one look is taken after the limit.
        let last = Instant::now() >= deadline;
        let seen = look().await;
        if holds(&seen) {
            return seen;
        }
        assert!(!last, "{place} never came to be what was looked for, in {limit:?}: it is {seen:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
#[should_panic(expected = "the page never came to be what was looked for, in 30ms: it is \"old\"")]
async fn says_what_it_saw_last_when_what_it_waits_for_never_comes() {
    comes_to(Duration::from_millis(30), "the page", async || "old", |page| *page == "new").await;
}
