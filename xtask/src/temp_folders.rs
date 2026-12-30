//! Static gate: a test takes its folder from the one helper that numbers each, and never names one under
//! `std::env::temp_dir()` itself. Named by the process id, it is another test's under `cargo test`, where all are threads
//! of one process (#1238), or a dead run's whose id came round again (`with_runsc` met one). For JavaScript the rule
//! pack has `temp-folder-by-name-javascript`.

use std::path::Path;

use regex_lite::Regex;

use crate::let_go_ports::test_code;
use crate::only_tests_build::TestFiles;

/// The folder asked for by its full name, or brought in with others by a `use`.
const ASKED: &str = r"\benv::(\{[^;]*)?\btemp_dir\b";

/// Where the folder is asked for by right: the helpers themselves, and what a contract is only told.
const HELPERS: [&str; 3] =
    ["crates/testkit/src/temp_dir.rs", "crates/testkit/src/runtime.rs", "xtask/src/temp_folder.rs"];

/// The most times each file may still ask for the folder itself. No number here ever goes up, and no file is added: a new
/// test takes the helper. Once a file asks no longer, its entry is refused.
const LEFT: &[(&str, usize)] = &[
    ("bins/cli/src/credentials.rs", 1),
    ("bins/control-plane/src/errors_fingerprint_tests.rs", 1),
    ("bins/control-plane/src/http/dashboard_tests.rs", 1),
    ("bins/control-plane/src/http/page_policy_tests.rs", 1),
    ("bins/control-plane/src/http/session_tests.rs", 1),
    ("crates/adapters/runc/src/network_upgrade.rs", 3),
    ("crates/contracts/src/version.rs", 1),
    ("crates/features/src/failed.rs", 1),
    // It only looks there, for what earlier runs left.
    ("crates/features/src/lib.rs", 1),
    ("crates/features/src/steps/crossing.rs", 1),
    // It numbers its own, and the testkit is built on this crate.
    ("crates/ports/src/authorized_keys_tests.rs", 1),
    ("xtask/src/affected_xtask_tests.rs", 1),
    ("xtask/src/changelog_tests.rs", 1),
    ("xtask/src/css_layers_tests.rs", 1),
    ("xtask/src/cursor_paths.rs", 1),
    ("xtask/src/dashboard_tests.rs", 1),
    // A lock that every run has to find at one name.
    ("xtask/src/deploy_scripts_caddy_tests.rs", 1),
    ("xtask/src/deploy_scripts_etc_weft_tests.rs", 1),
    ("xtask/src/deploy_scripts_sandbox.rs", 1),
    ("xtask/src/deploy_scripts_secrets_tests.rs", 1),
    ("xtask/src/deploy_scripts_tests.rs", 1),
    ("xtask/src/factory_check_history_tests.rs", 1),
    ("xtask/src/factory_check_paths_tests.rs", 1),
    ("xtask/src/factory_check_tests.rs", 1),
    ("xtask/src/gates.rs", 1),
    ("xtask/src/hygiene_root_tests.rs", 1),
    ("xtask/src/layout_tests.rs", 1),
    ("xtask/src/leave_behind_tests.rs", 2),
    ("xtask/src/let_go_ports_tests.rs", 1),
    ("xtask/src/licence_words.rs", 1),
    ("xtask/src/metadata_tests.rs", 1),
    ("xtask/src/mutants_tests.rs", 1),
    ("xtask/src/orphan_kills.rs", 1),
    ("xtask/src/orphan_kills_shells_tests.rs", 1),
    ("xtask/src/other_tree_tests.rs", 1),
    ("xtask/src/public_leaks_tests.rs", 1),
    ("xtask/src/scan.rs", 4),
    ("xtask/src/scenarios_tests.rs", 1),
    ("xtask/src/secret_shapes_tests.rs", 1),
    ("xtask/src/semgrep.rs", 2),
    ("xtask/src/shake_tests.rs", 1),
    ("xtask/src/site_buttons_tests.rs", 1),
    ("xtask/src/started_by_path_tests.rs", 2),
    ("xtask/src/team_sql_tests.rs", 1),
    ("xtask/src/test_files_tests.rs", 2),
    ("xtask/src/test_programs_tests.rs", 2),
    ("xtask/src/tool_hosts_docs_tests.rs", 1),
    ("xtask/src/tools_lib_tests.rs", 2),
    ("xtask/src/upgrade_wiring.rs", 1),
    ("xtask/src/workflows_actions_tests.rs", 1),
    // One of the two comes with #1275, written before this check: either may merge first.
    ("xtask/src/workflows_ci_tests.rs", 2),
    ("xtask/src/workflows_gh_tests.rs", 1),
    ("xtask/src/workflows_mac_tests.rs", 1),
    ("xtask/src/workflows_main_mac_tests.rs", 1),
    ("xtask/src/workflows_nightly_tests.rs", 2),
    ("xtask/src/workflows_ref_tests.rs", 1),
    ("xtask/src/workflows_release_tests.rs", 1),
    ("xtask/src/workflows_sh_tests.rs", 1),
    ("xtask/src/workflows_supply_tests.rs", 1),
    ("xtask/src/workflows_triggers_tests.rs", 1),
    ("xtask/src/workflows_walk_tests.rs", 3),
    ("xtask/tests/started_by_path.rs", 1),
];

pub(crate) fn shape(root: &Path, files: &[String], tests: &TestFiles) -> Vec<String> {
    problems(files, LEFT, tests, |file| std::fs::read_to_string(root.join(file)).ok())
}

/// What is wrong in `files`, whose texts `read` gives, and with the list of what is `left`.
fn problems(
    files: &[String],
    left: &[(&str, usize)],
    tests: &TestFiles,
    read: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut asking = Vec::new();
    for file in files.iter().filter(|file| file.ends_with(".rs") && !HELPERS.contains(&file.as_str())) {
        let lines = read(file).map_or_else(Vec::new, |text| asked(&text, tests.has(file)));
        if lines.is_empty() {
            continue;
        }
        asking.push(file.as_str());
        let most = left.iter().find(|(listed, _)| listed == file).map_or(0, |(_, most)| *most);
        if lines.len() > most {
            let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
            problems.push(format!(
                "{file}: a test names a folder under `env::temp_dir()` itself (line {}; {most} allowed in this file), and \
                 another test, or a run that was killed, can have the same: take {}",
                lines.join(", "),
                helper(file)
            ));
        }
    }
    for (listed, _) in left.iter().filter(|(listed, _)| !asking.contains(listed)) {
        problems.push(format!(
            "xtask/src/temp_folders.rs: `LEFT` has {listed}, which is gone or asks for `env::temp_dir()` no longer: take \
             it off the list"
        ));
    }
    problems
}

/// What a test of `file` takes instead.
fn helper(file: &str) -> &'static str {
    if file.starts_with("xtask/") {
        "`crate::temp_folder::TempFolder::new(\"label\")`, which numbers it and removes it when dropped"
    } else if file.starts_with("crates/contracts/") || file.starts_with("crates/ports/") {
        "a folder with a number of its own from `create_dir`, as `Home` in `crates/ports/src/authorized_keys_tests.rs` \
         does (the testkit is built on this crate)"
    } else {
        "`weft_testkit::TempDir::new(\"label\")`, which numbers it and removes it when dropped"
    }
}

/// The lines on which the tests in `text` ask for the folder, where `all` of it is of tests or its test items are. What ships is read by the rule pack's `shared-temp-folder`.
fn asked(text: &str, all: bool) -> Vec<usize> {
    // Most files never name it, and reading comments and strings out of every one is most of what this would take.
    if !text.contains("temp_dir") {
        return Vec::new();
    }
    let code = test_code(text, all);
    let Ok(asked) = Regex::new(ASKED) else { return Vec::new() };
    asked.find_iter(&code).map(|found| code[..found.start()].matches('\n').count() + 1).collect()
}

#[cfg(test)]
#[path = "temp_folders_tests.rs"]
mod tests;
