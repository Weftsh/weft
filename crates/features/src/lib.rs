//! Runs every scenario in `specs/features` that is not tagged `@pending` (or `@browser`: the dashboard's, which
//! Playwright runs, decision 0042; or `@upgrade`, `@load`, `@cost`, `@chaos`, `@timed`, `@vms`, `@conformance` and
//! `@stripe`, which tools/upgrade-test.sh, tools/load-test.sh, tools/cost-test.sh, tools/chaos-test.sh,
//! tools/timed-test.sh, tools/vm-test.sh, tools/conformance-test.sh and tools/stripe-test.sh carry out, decisions 0116,
//! 0118, 0162, 0121, 0123, 0124, 0131 and 0125), as
//! one test that nextest runs with the rest (`cargo nextest run -p weft-features`; add `--no-capture` to watch the
//! steps), and in CI in two parts, each on its own runner (`part.rs`). A step with no definition fails the run, so a
//! scenario cannot pass by being skipped.
//!
//! Everything here is test code, so it compiles only under `cfg(test)`.
// A broken promise must fail loudly, like a failing assertion. Cucumber hands each step its captures as
// owned Strings, so `needless_pass_by_value` cannot apply to step functions.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::needless_pass_by_value
    )
)]

#[cfg(test)]
mod answers;
#[cfg(test)]
mod browser;
#[cfg(test)]
mod failed;
#[cfg(test)]
mod only;
#[cfg(test)]
mod part;
#[cfg(test)]
mod scripted;
#[cfg(test)]
mod snapshots;
#[cfg(test)]
mod steps;
#[cfg(test)]
mod world;

/// Where the scenarios are.
#[cfg(test)]
const FEATURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../specs/features");

#[cfg(test)]
mod run {
    use cucumber::World as _;
    use cucumber::writer::Stats as _;

    use crate::failed::Failed;
    use crate::only::Only;
    use crate::part::{Part, Share};
    use crate::world::Weft;

    /// What this process holds in memory, as Linux counts it (`VmRSS`); nothing elsewhere.
    fn memory_held_mb() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let held = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
        held.and_then(|held| held.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) / 1024
    }

    #[test]
    fn every_user_promise_in_specs_features_holds() {
        // `WEFT_FEATURE=replicas` runs only the features whose file name holds it: the quick loop on one.
        // `WEFT_SCENARIO=replicas.feature:46` runs that scenario alone.
        let feature = std::env::var("WEFT_FEATURE").unwrap_or_default();
        let scenarios = std::env::var_os("WEFT_SCENARIO").map(|places| places.to_string_lossy().into_owned());
        let only = Only::asked(&feature, scenarios.as_deref()).unwrap();
        // `WEFT_FEATURE_PART=1/2` runs the first half of them: CI's Rust tests are in two parts, each on its own runner.
        let part = Part::named(&std::env::var("WEFT_FEATURE_PART").unwrap_or_default()).unwrap();
        let share = Share::new(only.clone(), part);
        let asked = share.clone();
        let failed = Failed::default();
        // Scenarios run side by side, and one of them reads what the control plane logs.
        weft_testkit::heard_on_every_thread();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let summary = runtime.block_on(
            Weft::cucumber()
                .with_writer(failed.beside_the_usual())
                .with_default_cli()
                .fail_on_skipped()
                .filter_run(crate::FEATURES, move |feature, _rule, scenario| asked.runs(feature, scenario)),
        );
        if let Some(said) = share.said() {
            println!("{said}");
        }
        for line in failed.lines() {
            println!("{line}");
        }
        let refused = only.refused();
        let unfit = crate::answers::unfit();
        assert!(unfit.is_empty(), "answers docs/openapi.json does not describe:\n{}", unfit.join("\n"));
        assert!(
            !summary.execution_has_failed(),
            "{} step(s) failed, {} parsing error(s), {} hook error(s): see the steps marked ✘ above{}",
            summary.failed_steps(),
            summary.parsing_errors(),
            summary.hook_errors(),
            refused.map(|refused| format!("\n{refused}")).unwrap_or_default()
        );
        assert!(refused.is_none(), "{}", refused.unwrap_or_default());
        let held = memory_held_mb();
        assert!(
            held < 2_048,
            "the scenarios held {held} MB at their end, 900 once: what one leaves behind is there for every later one, \
             and starting a process costs what its parent holds, so steps run out of time that never did before"
        );
        // A scenario's servers go with it, their loops and their folders. Every scenario runs on this one runtime,
        // so a loop nothing stopped kept writing into a folder its scenario had removed, and made it again. An
        // agent slower to stop than its scenario waited removes its folder once it has: those are waited for first.
        let late = crate::steps::late::ended(std::time::Duration::from_secs(120));
        assert!(
            late.is_empty(),
            "the agents of these servers had not stopped 120 s after their scenarios ended: {late:?}"
        );
        let mark = format!("weft-features-agent-{}-", std::process::id());
        let left: Vec<String> = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(&mark))
            .collect();
        assert!(
            left.is_empty(),
            "the folders of servers whose scenarios had ended were still there: {left:?}"
        );
    }
}
