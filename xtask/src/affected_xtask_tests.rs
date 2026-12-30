//! How a change to xtask is planned, and how long CI gives a plan.

use super::*;

#[test]
fn runs_the_web_gates_for_the_xtask_code_that_runs_them_and_no_other() {
    for runs_them in [
        "xtask/src/gates.rs",
        "xtask/src/legs.rs",
        "xtask/src/dashboard.rs",
        "xtask/src/site.rs",
        "xtask/src/app_sdk.rs",
    ] {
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
    for every_gate in ["xtask/src/gates.rs", "xtask/src/background.rs", "xtask/src/rust_test_run.rs"] {
        let plan = plan_for(&files(&[every_gate, "xtask/src/site.rs"]), &workspace());
        assert_eq!(plan.rust, Scope::Everything, "{every_gate}");
    }
}

/// `web_rules.rs` got a tests file of its own, which was in no list: the next change to a rule and its test ran every
/// crate's gates. A file split off one of these is found by its name here, not by a list.
#[test]
fn tests_only_xtask_for_the_tests_of_its_code_that_runs_the_web_gates_alone() {
    let tracked = crate::scan::repo_files(crate::own_tree::whole()).unwrap();
    let split_off: Vec<(&str, String)> = RUNS_WEB_GATES_ONLY
        .iter()
        .map(|module| (*module, module.replace(".rs", "_tests.rs")))
        .filter(|(_, tests)| tracked.contains(tests))
        .collect();
    assert!(!split_off.is_empty(), "none of them has a tests file, so this holds nothing");
    let run_more: Vec<&String> = split_off
        .iter()
        .filter(|(module, tests)| {
            let alone = plan_for(&files(&[tests]), &workspace());
            let module_alone = plan_for(&files(&[module]), &workspace());
            let both = plan_for(&files(&[module, tests]), &workspace());
            let web = |plan: &Plan| (plan.site.clone(), plan.dashboard, plan.app_sdk, plan.web_lint);
            alone.rust != crates(&["xtask"])
                || both.rust != crates(&["xtask"])
                || web(&both) != web(&module_alone)
        })
        .map(|(_, tests)| tests)
        .collect();
    assert!(run_more.is_empty(), "add these to RULES_ALONE (affected_rules.rs): {run_more:#?}");
    for every_gate in ["xtask/src/gates.rs", "xtask/src/background.rs", "xtask/src/rust_test_run.rs"] {
        for (_, tests) in &split_off {
            let plan = plan_for(&files(&[every_gate, tests]), &workspace());
            assert_eq!(plan.rust, Scope::Everything, "{every_gate} beside {tests}");
        }
    }
}

#[test]
fn tests_only_xtask_for_a_static_rule_which_every_run_checks_every_file_against() {
    for rule in
        ["xtask/src/workflows_supply.rs", "xtask/src/scan.rs", "xtask/src/deploy_scripts_build_tests.rs"]
    {
        let plan = plan_for(&files(&[rule]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{rule}");
        assert!(!plan.deny && plan.specs == Specs::Skip && plan.site.is_none(), "{rule}");
    }
    let plan = plan_for(&files(&[".unslop/ast-grep/rules/lock-taken-twice.yml"]), &workspace());
    assert_eq!(plan.rust, crates(&[]));
    // Beside a rule, what sets how clippy judges a crate is still every crate's.
    let plan = plan_for(&files(&["xtask/src/scan.rs", ".unslop/clippy.toml"]), &workspace());
    assert_eq!(plan.rust, Scope::Everything);
}

#[test]
fn tests_xtask_for_the_script_a_merge_waits_for_and_for_the_factorys_own() {
    for script in ["tools/factory-check.sh", "tools/factory/claim.py"] {
        let plan = plan_for(&files(&[script]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{script}");
    }
}

/// `record.test.mjs` runs the real `run.sh`, and no workflow ran it when that alone changed.
#[test]
fn tests_xtask_for_every_script_of_the_walk() {
    for script in ["tools/walk.sh", "tools/walk/walked.sh", "tools/walk/run.sh", "tools/walk/compare.mjs"] {
        let plan = plan_for(&files(&[script]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{script}");
    }
}

/// `.config/nextest.toml` says how every crate's tests are run. A `retries` in it, or a line that breaks it, was green on
/// its own, and failed the next change that ran a test.
#[test]
fn tests_every_crate_for_the_settings_its_tests_are_run_with() {
    let plan = plan_for(&files(&[".config/nextest.toml"]), &workspace());
    assert_eq!(plan.rust, Scope::Everything);
    assert!(plan.site.is_none() && !plan.dashboard && !plan.app_sdk && plan.specs == Specs::Skip);
}

/// The crates that nextest's settings run the set-up script of that name before the tests of.
fn started_with(setup: &str, settings: &str) -> BTreeSet<String> {
    let runs_it = format!("\nsetup = \"{setup}\"");
    settings
        .split("\n[")
        .filter(|section| section.contains(&runs_it))
        .flat_map(|section| section.split("package(").skip(1))
        .filter_map(|rest| rest.split(')').next().map(str::to_owned))
        .collect()
}

/// nextest runs `linked-tmp.sh` before the tests of the crates its settings name, and a change to it ran xtask's alone.
#[test]
fn tests_every_crate_whose_tests_start_with_the_linked_tmpdir() {
    let named = started_with("linked-tmp", include_str!("../../.config/nextest.toml"));
    assert_eq!(Scope::Packages(named.clone()), crates(&["weft-cli", "weft-folders", "xtask"]));
    let plan = plan_for(&files(&["tools/lib/linked-tmp.sh"]), &workspace());
    assert_eq!(plan.rust, Scope::Packages(named));
}

/// The script that opens `/dev/net/tun` before the container tests, and the one that holds the function it calls.
#[test]
fn tests_every_crate_whose_tests_start_with_the_device_open() {
    let named = started_with("open-tun", include_str!("../../.config/nextest.toml"));
    assert_eq!(Scope::Packages(named), crates(&["weft-adapter-runc"]));
    for script in ["tools/lib/open-tun.sh", "tools/lib/e2e-server.sh"] {
        let plan = plan_for(&files(&[script]), &workspace());
        assert_eq!(plan.rust, crates(&["weft-adapter-runc", "xtask"]), "{script}");
    }
}

/// Every filter of the settings was read, so a time limit for one crate's tests failed the tests above.
#[test]
fn a_setting_of_another_kind_starts_no_crate_with_a_script() {
    let settings = r#"
[[profile.default.overrides]]
filter = "package(weft-domain)"
slow-timeout = "60s"

[[profile.default.scripts]]
filter = "package(xtask) or package(weft-cli)"
setup = "linked-tmp"

[[profile.default.scripts]]
filter = "package(weft-folders)"
setup = "open-tun"

[[profile.default.overrides]]
filter = "package(weft-ports)"
slow-timeout = "60s"
"#;
    assert_eq!(Scope::Packages(started_with("linked-tmp", settings)), crates(&["weft-cli", "xtask"]));
    assert_eq!(Scope::Packages(started_with("open-tun", settings)), crates(&["weft-folders"]));
}

/// `cargo xtask check` takes one of node's tests anywhere under `tools/`, so adding or changing it has to run it.
#[test]
fn tests_xtask_for_a_test_in_node_anywhere_under_tools() {
    for test in ["tools/conformance/a.test.mjs", "tools/e2e/pay.test.mjs", "tools/new.test.mjs"] {
        let plan = plan_for(&files(&[test]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{test}");
    }
}

/// Codes that moved out of `stripe.mjs` broke the walk that read them there, and nothing said so before it ran.
#[test]
fn tests_xtask_for_the_stand_in_the_walk_takes_its_promotion_codes_from() {
    for script in ["tools/e2e/stripe.mjs", "tools/e2e/stripe-invoices.mjs"] {
        let plan = plan_for(&files(&[script]), &workspace());
        assert_eq!(plan.rust, crates(&["xtask"]), "{script}");
    }
}

/// `needs.sh` takes what it looks for from the code itself: what is written another way there fails here, not as a walk
/// that refuses to start.
#[test]
fn tests_xtask_for_the_code_the_walk_reads() {
    let needs = include_str!("../../tools/walk/needs.sh");
    let read: Vec<&str> = needs
        .split(|c: char| c.is_whitespace() || "=\"$();".contains(c))
        .filter_map(|word| {
            word.find("crates/").and_then(|at| word.get(at..)).filter(|file| file.ends_with(".rs"))
        })
        .collect();
    assert_eq!(read.len(), 2, "{read:?}");
    for file in read {
        let plan = plan_for(&files(&[file]), &workspace());
        assert!(matches!(&plan.rust, Scope::Packages(tested) if tested.contains("xtask")), "{file}");
    }
}

/// `parted.rs` names the test that runs the scenarios and the variable it reads. A rename there ran none of xtask's tests,
/// and failed the next change that did.
#[test]
fn tests_xtask_for_the_code_of_the_scenarios_runner_that_it_reads() {
    for file in [
        "crates/features/src/lib.rs",
        "crates/features/src/part.rs",
        "crates/features/src/scripted.rs",
        "crates/features/src/steps/apps.rs",
        "web/dashboard/tests/steps/deployments.ts",
    ] {
        let plan = plan_for(&files(&[file]), &workspace());
        assert!(matches!(&plan.rust, Scope::Packages(tested) if tested.contains("xtask")), "{file}");
    }
}

/// Each is read or run by name in the test beside it, and a change to it alone ran none of xtask's: it could break that
/// test in a pull request that was green, and fail the next one that did run it.
#[test]
fn tests_xtask_for_every_file_that_a_test_of_its_own_names() {
    let named = [
        ("tools/cla-check.sh", "changelog_tests.rs"),
        ("tools/release-notes.sh", "changelog_tests.rs"),
        ("tools/pin-actions.sh", "workflows_supply_tests.rs"),
        ("tools/branch-rules.sh", "branch_rules_tests.rs"),
        ("web/site/src/docs-links.mjs", "affected_docs_tests.rs"),
        ("web/site/tests/steps/licence.ts", "affected_docs_tests.rs"),
        ("web/site/tests/lighthouse.mjs", "affected_web_tests.rs"),
        ("web/site/tests/serve.mjs", "started_by_path_tests.rs"),
        ("web/dashboard/playwright.config.ts", "workflows_again_tests.rs"),
        ("web/site/playwright.config.ts", "affected_web_reads.rs"),
        ("web/site/src/content-starter.ts", "security/reader_copy.rs"),
        ("web/package.json", "affected_web_tests.rs"),
        ("web/app-sdk/package.json", "shake_tests.rs"),
        ("web/dashboard/package.json", "shake_tests.rs"),
        ("web/guardrails/package.json", "shake_tests.rs"),
        ("web/sdk/package.json", "shake_tests.rs"),
        ("web/site/package.json", "shake_tests.rs"),
        ("web/ui/package.json", "shake_tests.rs"),
        ("README.md", "readme_status.rs"),
        (".gitignore", "public_leaks_tests.rs"),
        (".semgrep/secret-compared-with-eq.yml", "secret_shapes_tests.rs"),
        ("docs/decisions/0526-the-walk-of-a-pull-request-is-spread.md", "workflows_walk_tests.rs"),
        ("bins/control-plane/src/http/mod.rs", "rust_test_run.rs"),
        ("bins/control-plane/src/http/database_trips_loops_history_tests.rs", "postgres.rs"),
        ("bins/cli/src/args.rs", "site_cli_tests.rs"),
        ("crates/features/src/failed.rs", "shake_scenarios_tests.rs"),
        (".unslop/ast-grep/rules/secret-in-log.yml", "secret_shapes_tests.rs"),
        (".unslop/ast-grep/rules/test-wait-counted-in-looks.yml", "rule_pack_tests.rs"),
        ("fuzz/fuzz_targets/agent_protocol.rs", "fuzz_tests.rs"),
        ("specs/features/replicas.feature", "shake_scenarios_tests.rs"),
        ("specs/features/dashboard/deployments.feature", "shake_dashboard_tests.rs"),
        ("specs/tla/MacRunsMC.cfg", "workflows_main_mac_tests.rs"),
        ("specs/tla/MainDeploysMC.must-fail-builds.cfg", "workflows_queues_tests.rs"),
        ("specs/tla/MainDeploysMC.must-fail-cancels.cfg", "workflows_queues_tests.rs"),
        ("specs/tla/MainDeploysMC.must-fail-queue.cfg", "workflows_queues_tests.rs"),
        ("specs/tla/MainDeploysMC.must-fail-supersede.cfg", "workflows_queues_tests.rs"),
    ];
    let starts_none = |file: &str| !plan_for(&files(&[file]), &workspace()).rust.has("xtask");
    let forgotten: Vec<_> = named.into_iter().filter(|(file, _)| starts_none(file)).collect();
    assert!(
        forgotten.is_empty(),
        "a change to one of these alone does not run the test beside it: {forgotten:#?}"
    );
}

#[test]
fn every_rule_left_out_of_a_full_run_is_a_file_there_is() {
    let root = crate::own_tree::whole();
    let tracked = crate::scan::repo_files(root).unwrap();
    for rule in RULES_ALONE.iter().chain(READ_BY_TESTS.iter().map(|(read, _)| read)) {
        assert!(tracked.iter().any(|file| file.starts_with(rule)), "nothing is named {rule}");
    }
}

#[test]
fn names_the_crate_a_moved_file_left_and_a_name_git_would_quote() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a")).unwrap();
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let done =
            crate::test_programs::program("git").args(who).args(args).current_dir(&dir).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join("a/lib.rs"), "fn one() {}\nfn two() {}\nfn three() {}\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "one"]);
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::rename(dir.join("a/lib.rs"), dir.join("b/lib.rs")).unwrap();
    std::fs::write(dir.join("b/café.rs"), "").unwrap();
    git(&["add", "-A"]);
    let changed = changed_files(&dir, "HEAD").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(changed, Some(files(&["a/lib.rs", "b/café.rs", "b/lib.rs"])));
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
    for no_tests in [&["web/dashboard/src/app/page.tsx"][..], &["docs/e2e/47-a-custom-domains-dns-record.md"]]
    {
        assert_eq!(plan_for(&files(no_tests), &workspace()).gate_minutes(), 14, "{no_tests:?}");
    }
}
