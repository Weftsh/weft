//! The waits of the steps: for one thing that a server's agent does on a thread of its own, such as sending to the team's
//! bucket (`comes_to`), and for several that come one after another, such as each server's next call (`all_come`).

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::time::Duration;

use super::time_that_ran::Limit;

/// Looks until `holds` says that what `look` sees is what the step waits for. When `limit` has passed without it the step
/// fails, saying what `look` saw last at `place`: a limit no busy machine needs, as one that finds it sooner goes on.
pub(super) async fn comes_to<T: Debug>(
    limit: Duration,
    place: &str,
    look: impl AsyncFn() -> T,
    holds: impl Fn(&T) -> bool,
) {
    let waited = Limit::of(limit);
    loop {
        // Judged before the look, so that however long this thread was held up, one look is taken after the limit.
        let last = waited.is_over();
        let seen = look().await;
        if holds(&seen) {
            return;
        }
        assert!(!last, "{place} never came to hold what was looked for, in {limit:?}: it lists {seen:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What a look at several things finds: nothing, once all of them have come; otherwise which are still missing, and what
/// to say of them if no more comes.
pub(super) type Look = Result<(), (BTreeSet<String>, String)>;

/// The look that finds `still` missing, each by its name and with what to say of it.
pub(super) fn missing(still: Vec<(String, String)>) -> Look {
    if still.is_empty() {
        return Ok(());
    }
    let (names, words): (BTreeSet<String>, Vec<String>) = still.into_iter().unzip();
    Err((names, words.join("; ")))
}

/// The limit of a wait for several things: each has it from the one that came before, never all of them together, or a
/// busy machine uses it up while every one of them is in time (#1957, #1993, #1998). Each counts once, however often it
/// goes missing again, so what never comes ends the wait.
#[derive(Debug)]
pub(super) struct EachComes {
    within: Duration,
    /// Begun when the last of them came.
    limit: Limit,
    /// Those missing at every look so far.
    left: Option<BTreeSet<String>>,
    /// How much time `apart` has left out: never more than `within`.
    left_out: Duration,
}

impl EachComes {
    pub(super) fn within(within: Duration) -> Self {
        Self { within, limit: Limit::of(within), left: None, left_out: Duration::ZERO }
    }

    /// Whether none came for too long. Ask before a look: one is then taken after the limit, however long the step was
    /// held up.
    pub(super) fn is_over(&self) -> bool {
        self.limit.is_over()
    }

    /// A look found `still` missing: what is missing no more has come.
    pub(super) fn sees(&mut self, still: &BTreeSet<String>) {
        let before = self.left.take().unwrap_or_else(|| still.clone());
        let left: BTreeSet<String> = before.intersection(still).cloned().collect();
        if left.len() < before.len() {
            self.limit = Limit::of(self.within);
        }
        self.left = Some(left);
    }

    /// Waits for `other`, which has limits of its own: its time is not taken from what is waited for here, up to `within`
    /// for all such waits together. With no end to it, what never comes would end the wait only much later (#2014).
    pub(super) async fn apart<T>(&mut self, other: impl Future<Output = T>) -> T {
        let before = self.limit.ran();
        let done = other.await;
        let more = self.limit.ran().saturating_sub(before).min(self.within.saturating_sub(self.left_out));
        self.left_out += more;
        self.limit.longer_by(more);
        done
    }
}

/// Looks until everything `look` looks for has come, each `within` that long from the one before it. When one has not, it
/// gives what the last look had to say.
pub(super) async fn all_come(within: Duration, mut look: impl AsyncFnMut() -> Look) -> Result<(), String> {
    let mut each = EachComes::within(within);
    loop {
        let over = each.is_over();
        let Err((still, why)) = look().await else { return Ok(()) };
        each.sees(&still);
        if over && each.is_over() {
            return Err(why);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
#[path = "comes_to_tests.rs"]
mod tests;
