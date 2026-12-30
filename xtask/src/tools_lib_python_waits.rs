//! Static check: a Python test under `tools/` that waits for a program gives it a minute or more. The limit only says "this
//! hangs", and costs nothing while nothing hangs: these tests gave what they started or stopped 2 to 30 seconds (#2380).
//!
//! It reads `time.monotonic() + N`, `.wait(N)`, `.settimeout(N)`, `timeout=N` in any call and as a function's default
//! (#2381), and a `for ... in range(N)` that sleeps and that a `break` or `return` leaves early, as its count times all the
//! sleeps in it, whichever of them run. A limit that is not written in numbers is refused too. `# short: <why>` at the end
//! of its line lets off one that is meant to be short, or that only passes on what its caller gave.
//!
//! It does not see a limit under another name (`run_it("up", within=5)` in `stack_test.py`, which is meant to be short), nor
//! one with no name (`communicate(None, 5)`), in a dictionary (`**{"timeout": 5}`) or set as an attribute
//! (`handler.timeout = 5`). Nor does it see how long a `while` goes on that compares the clock without a sum
//! (`time.monotonic() - began < 5`), a loop over anything but `range`, another clock (`time.time()`), a clock or a sleep
//! that another file has given a name of its own, nor a `wait` that is called by another name. What a clock said is followed
//! into a name or an attribute, not into an argument, a list or a dictionary. A lambda that is only a clock plus something
//! passes, as a stand-in clock. Nor does it see whether what is waited for ends by itself within the wait, and so passes
//! on a broken script: a stand-in outlasts the wait by far, or the test looks at more than its end (#2388).

use std::path::Path;

use crate::tools_python::{found_by, list_python};

/// The checker, held next to this file so a change to it rebuilds xtask.
const CHECKER: &str = include_str!("tools_lib_python_waits_check.py");

/// Each short or unreadable wait in a `*_test.py` under `tools/` at `root`.
pub(super) fn shape(root: &Path) -> Vec<String> {
    let mut files = match list_python(root) {
        Ok(files) => files,
        Err(error) => return vec![error],
    };
    files.retain(|file| file.to_string_lossy().ends_with("_test.py"));
    if files.is_empty() {
        return Vec::new();
    }
    found_by("tools_lib_python_waits_check.py", CHECKER, root, &files)
}

#[cfg(test)]
#[path = "tools_lib_python_waits_tests.rs"]
mod tests;
