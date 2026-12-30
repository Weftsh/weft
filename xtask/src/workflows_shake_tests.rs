//! CI's workflow held to what `cargo xtask shake` needs of a runner.

use super::super::jobs;
use crate::own_tree::file;

/// Without it `shake` is red, and so is xtask's own test of it, which `rust` runs.
#[test]
fn the_jobs_that_hold_up_a_tests_threads_have_strace_before_they_do() {
    let jobs = jobs(&std::fs::read_to_string(file(".github/workflows/ci.yml")).unwrap());
    for (name, runs) in [("shake", "cargo xtask shake"), ("rust", "--leg rust")] {
        let steps = &jobs.iter().find(|job| job.name == name).unwrap().steps;
        let at = |part: &str| steps.iter().position(|s| s.run.as_ref().is_some_and(|run| run.contains(part)));
        let installs = at("command -v strace || sudo apt-get install ");
        assert!(installs.is_some() && installs < at(runs), "{name}: {installs:?}");
    }
}
