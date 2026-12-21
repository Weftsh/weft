//! How a change to xtask is planned, and how long CI gives a plan.

use super::*;

#[test]
fn runs_the_web_gates_for_the_xtask_code_that_runs_them_and_no_other() {
    for runs_them in
        ["xtask/src/gates.rs", "xtask/src/dashboard.rs", "xtask/src/site.rs", "xtask/src/app_sdk.rs"]
    {
        let plan = plan_for(&files(&[runs_them]), &workspace());
        assert!(plan.site.is_some() && plan.dashboard && plan.app_sdk && plan.web_lint, "{runs_them}");
    }
    // The fuzz, mutants and coverage commands are xtask's too, and every Rust gate runs for them, as for any of
    // xtask's code; none of the web gates does.
    for elsewhere in
        ["xtask/src/fuzz.rs", "xtask/src/mutants.rs", "xtask/src/coverage.rs", "xtask/src/main.rs"]
    {
        let plan = plan_for(&files(&[elsewhere]), &workspace());
        assert_eq!(plan.rust, Scope::Everything, "{elsewhere}");
        assert!(plan.site.is_none() && !plan.dashboard && !plan.app_sdk && !plan.web_lint, "{elsewhere}");
    }
}

#[test]
fn tests_only_xtask_for_its_code_that_runs_the_web_gates_alone() {
    // Nothing a Rust test sees changes with them: xtask's own tests run, and the web gates they run.
    for web_only in RUNS_WEB_GATES_ONLY {
        let plan = plan_for(&files(&[web_only]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{web_only}");
        assert!(plan.web_lint && !plan.deny, "{web_only}");
    }
    // What runs every gate, the Rust ones among them, stays a global input, alone or beside one of them.
    for every_gate in ["xtask/src/gates.rs", "xtask/src/background.rs", "xtask/src/rust_tests.rs"] {
        let plan = plan_for(&files(&[every_gate, "xtask/src/site.rs"]), &workspace());
        assert_eq!(plan.rust, Scope::Everything, "{every_gate}");
    }
}

#[test]
fn gives_the_rust_leg_eighteen_minutes_when_it_runs_crate_tests() {
    // Browser legs run beside it (decision 0208): wall clock is the longest leg, not their sum.
    // Eighteen minutes is the ubuntu-latest floor so a ~12-minute full-workspace run cannot flake-timeout
    // (run 50892613474); fourteen minutes keeps proportional headroom when the rust leg skips crate tests.
    assert_eq!(Plan::EVERYTHING.gate_minutes(), 18);
    for with_tests in [
        &["xtask/src/gates.rs"][..],
        &["crates/ports/src/lib.rs", "web/dashboard/src/app/page.tsx"],
        &["Cargo.lock"],
        &["crates/ports/src/lib.rs"],
    ] {
        assert_eq!(plan_for(&files(with_tests), &workspace()).gate_minutes(), 18, "{with_tests:?}");
    }
    // A change that starts no crate tests keeps the shorter rust-leg budget.
    for no_tests in [&["web/dashboard/src/app/page.tsx"][..], &["docs/guide.md"]] {
        assert_eq!(plan_for(&files(no_tests), &workspace()).gate_minutes(), 14, "{no_tests:?}");
    }
}
