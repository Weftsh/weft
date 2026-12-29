//! The files that hold a static rule and nothing else, a list written by hand: a new check's file joins it.

/// What only the static checks and the rule pack read, both of which every run starts with on every file: a change to
/// a rule runs xtask's own tests, which hold each rule to what broke it, and no crate's, which it cannot move. Before,
/// a new rule cost a full run, which is a reason not to write one (decision 0215).
pub(super) const RULES_ALONE: [&str; 35] = [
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
    "xtask/src/web_tests_tests.rs",
];
