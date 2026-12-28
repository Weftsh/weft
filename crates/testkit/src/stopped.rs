//! What is told of a program that is stopped at its limit.

use std::fmt::Debug;
use std::time::Duration;

/// Holds `run`, which stops a program that hangs at the limit it is given, to what `told` says for that limit as an
/// error names it. A busy machine may use up a short limit before the program has printed what it hangs after, so one
/// that told something else is given a longer one, and the longest decides. Before it hangs the program does the same
/// each time, and it hangs for longer than 30 seconds. One that ends by itself is given a minute, and not this.
pub fn told_when_stopped<T: Debug + PartialEq>(run: impl Fn(Duration) -> T, told: impl Fn(&str) -> T) {
    for (limit, named) in [(Duration::from_millis(500), "500 ms"), (Duration::from_secs(5), "5 s")] {
        if run(limit) == told(named) {
            return;
        }
    }
    assert_eq!(run(Duration::from_secs(30)), told("30 s"));
}
