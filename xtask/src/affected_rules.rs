//! The files that hold a static rule and nothing else, a list written by hand: a new check's file joins it.

/// What only the static checks and the rule pack read, both of which every run starts with on every file, so a change
/// to one runs no other crate's tests, which it cannot move. One of xtask's files runs xtask's own tests, which hold
/// each check to what broke it. The pack under `.unslop/` runs none, as `cargo xtask check` holds it at every run, but
/// for the files of it that a test reads by name (`READ_BY_TESTS`). Before, a new rule cost a full run, which is a
/// reason not to write one (decision 0215).
pub(super) const RULES_ALONE: [&str; 38] = [
    ".unslop/ast-grep/",
    ".unslop/sgconfig.yml",
    ".unslop/requirements.txt",
    "xtask/build.rs",
    "xtask/src/affected_web_reads",
    "xtask/src/astro_css",
    "xtask/src/changelog",
    "xtask/src/cursor_paths",
    "xtask/src/date_millis",
    "xtask/src/deploy_scripts",
    "xtask/src/doc_links",
    "xtask/src/guide_settings",
    "xtask/src/licence_words",
    "xtask/src/map.rs",
    "xtask/src/migrations",
    "xtask/src/orphan_kills",
    "xtask/src/own_",
    "xtask/src/posthog",
    "xtask/src/public_leaks",
    "xtask/src/rule_pack",
    "xtask/src/scan",
    "xtask/src/secret_shapes",
    "xtask/src/security",
    "xtask/src/shipped_test_names",
    "xtask/src/site_cli",
    "xtask/src/site_copy",
    "xtask/src/site_prose",
    "xtask/src/team_sql",
    "xtask/src/test_files",
    "xtask/src/tool_hosts",
    "xtask/src/tools_",
    "xtask/src/upgrade_wiring",
    // Which areas a walk is of: no gate walks.
    "xtask/src/walk_",
    "xtask/src/web_graph",
    "xtask/src/workflows",
    // The tests of `RUNS_WEB_GATES_ONLY`'s files, where they have one of their own: no gate runs otherwise for them.
    "xtask/src/dashboard_tests.rs",
    "xtask/src/web_rules_tests.rs",
    "xtask/src/web_suites_tests.rs",
];
