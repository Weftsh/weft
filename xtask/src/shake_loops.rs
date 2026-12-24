//! Loops that never end, so that a test has to wait for its turn as it does on a busy machine.
//!
//! Each runs in a session of its own: Linux shares its processors by session, so loops in one would count as one
//! program and hold nobody up. There the terminal's Ctrl-C does not reach them, and nothing can clean up after a
//! `kill -9`. So a loop looks itself whether the program that started it is still its parent, and ends when it is not.

use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::Result;

/// What `xtask` is started with to be a loop, before the id of the process it belongs to.
pub(crate) const COMMAND: &str = "shake-loop";

/// How many times a loop turns before it looks for its parent: some milliseconds.
const TURNS: u32 = 1_000_000;

pub(crate) struct Loops(Vec<Child>);

impl Loops {
    /// Starts `count` of them, each as `program args <the id of this process>`.
    pub(crate) fn start(count: usize, program: &Path, args: &[&str]) -> Result<Self> {
        let mut loops = Self(Vec::with_capacity(count));
        for _ in 0..count {
            // setsid becomes the program it is given, as whoever starts it here is no leader of a group: so the loop
            // stays a child of this process.
            let started = Command::new("setsid")
                .arg(program)
                .args(args)
                .arg(std::process::id().to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .map_err(|error| format!("no loop started with `setsid`, which Linux has: {error}"))?;
            loops.0.push(started);
        }
        Ok(loops)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn ids(&self) -> Vec<u32> {
        self.0.iter().map(Child::id).collect()
    }
}

impl Drop for Loops {
    fn drop(&mut self) {
        // All are told before one is waited for: on a machine this busy each wait is long.
        for one in &mut self.0 {
            drop(one.kill());
        }
        for one in &mut self.0 {
            drop(one.wait());
        }
    }
}

/// Is a loop, for as long as `parent` is the process that this one belongs to.
pub(crate) fn turn(parent: Option<&str>) -> Result {
    let parent: u32 = parent.ok_or("a loop is told whose it is")?.parse()?;
    while std::os::unix::process::parent_id() == parent {
        for turn in 0..TURNS {
            std::hint::black_box(turn);
        }
    }
    Ok(())
}

// A Mac has no `setsid` program, and `shake` says so there.
#[cfg(all(test, target_os = "linux"))]
#[path = "shake_loops_tests.rs"]
mod tests;
