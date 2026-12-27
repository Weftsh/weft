use std::path::{Path, PathBuf};

use super::{
    Taken, by_the_web, command, is_of_the_tools, is_of_the_web, of_the_tools, refusal, shape, unrun,
};
use crate::tools_lib;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn web() -> Taken {
    by_the_web(&root()).unwrap()
}

fn repo_files() -> Vec<String> {
    crate::scan::repo_files(&root()).unwrap()
}

/// Node's tests that only run where the walk does, and why a Mac cannot run them.
const LINUX_ONLY: [(&str, &str); 2] = [
    ("tools/walk/verdict.test.mjs", "run.sh ends an area that takes too long with GNU's timeout"),
    (
        "tools/walk/walked.test.mjs",
        "the walk runs the real programs, which takes root, /proc and GNU's stat and touch",
    ),
];

/// Runs `tests` in one `node --test`; what it said of those that failed, when one did.
fn run(root: &Path, node: &str, tests: &[String]) -> Result<(), String> {
    if tests.is_empty() {
        return Err("no test of node's was found under tools/".to_owned());
    }
    let ran = command(root, node, tests).output();
    let ran = ran.map_err(|error| format!("{node} does not start: {error}"))?;
    if ran.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&ran.stdout);
    let failed = said.split_once("failing tests:").map_or(said.as_ref(), |(_, failed)| failed);
    Err(format!("{}{failed}", String::from_utf8_lossy(&ran.stderr)))
}

#[test]
fn the_tools_own_tests_in_node_pass() {
    let mut tests = of_the_tools(&root(), &repo_files()).unwrap();
    tests.retain(|test| {
        !LINUX_ONLY.iter().any(|(name, why)| test == name && tools_lib::left_out_on_a_mac(test, why))
    });
    if let Err(failed) = run(&root(), "node", &tests) {
        panic!("{failed}");
    }
}

/// As #1524 found: with it node writes a colour code between a case's name and its time, and what waits for both to be in
/// the report waits forever. Held here, as nothing sets it in CI.
#[test]
fn keeps_the_callers_colours_out_of_nodes_report() {
    let command = command(&root(), "node", &[]);
    assert!(command.get_envs().any(|(name, value)| name == "FORCE_COLOR" && value.is_none()), "{command:?}");
}

#[test]
fn says_what_node_said_of_the_test_that_failed_and_of_no_other() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-node-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let test = |name: &str, holds: &str| {
        let text = format!("import test from \"node:test\";\ntest(\"{name}\", () => {{ {holds} }});\n");
        std::fs::write(dir.join(format!("{name}.test.mjs")), text).unwrap();
        format!("{name}.test.mjs")
    };
    let (good, bad) = (test("holds", ""), test("breaks", "throw new Error(\"a deliberate failure\");"));
    assert_eq!(run(&dir, "node", std::slice::from_ref(&good)), Ok(()));
    let said = run(&dir, "node", &[good.clone(), bad]).unwrap_err();
    assert!(said.contains("breaks") && said.contains("a deliberate failure"), "{said}");
    assert!(!said.contains("holds"), "{said}");
    assert!(run(&dir, "no-such-node", &[good]).unwrap_err().contains("does not start"));
    assert!(run(&dir, "node", &[]).unwrap_err().contains("no test"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file that stops before its tests, or between them, has no failure of its own: node says only 'test failed' of it.
#[test]
fn says_what_node_said_of_a_file_that_does_not_load_or_ends_early() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-node-loads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = "import test from \"node:test\";\nconsole.log(\"chatter\");\ntest(\"holds\", () => {});\n";
    std::fs::write(dir.join("good.test.mjs"), good).unwrap();
    for (text, why) in [
        ("import \"no-such-package\";", "Cannot find package 'no-such-package'"),
        ("import { moved } from \"node:fs\";", "does not provide an export named 'moved'"),
        ("const x = ;", "SyntaxError"),
        ("console.log(\"\u{2714} no database\"); process.exit(3);", "\u{2714} no database"),
        ("process.exit(3);", "exit code 3"),
    ] {
        std::fs::write(dir.join("bad.test.mjs"), text).unwrap();
        let said = run(&dir, "node", &["good.test.mjs".to_owned(), "bad.test.mjs".to_owned()]).unwrap_err();
        assert!(said.contains("bad.test.mjs") && said.contains(why), "{text}: {said}");
        assert!(!said.contains("chatter") && !said.contains("holds"), "{text}: {said}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn passes_the_repositorys_own_and_finds_the_walks_among_them() {
    let files = repo_files();
    assert_eq!(shape(&root(), &files), Vec::<String>::new());
    let of_the_tools = of_the_tools(&root(), &files).unwrap();
    for (test, _) in LINUX_ONLY {
        assert!(of_the_tools.iter().any(|file| file == test), "{test} is gone, or runs elsewhere");
    }
    // It opens a browser, which the Rust tests' runner has no Playwright for: `test:walk` in web/package.json has it.
    assert!(!of_the_tools.iter().any(|file| file == "tools/walk/browser.test.mjs"), "{of_the_tools:?}");
}

/// As both stood on `main`: `prebuilt-bins_test.sh` until #85, the walk's until #471.
#[test]
fn refuses_a_test_whose_runner_is_gone() {
    let web = web();
    let by_the_web = |file: &str| is_of_the_web(file, &web);
    let script = ["tools/lib/prebuilt-bins_test.sh".to_owned()];
    assert_eq!(unrun(&script, &[&is_of_the_tools, &by_the_web]), script);
    assert!(unrun(&script, &[&tools_lib::takes]).is_empty());
    let walked = ["tools/walk/walked.test.mjs".to_owned()];
    assert_eq!(unrun(&walked, &[&tools_lib::takes, &by_the_web]), walked);
    assert!(unrun(&walked, &[&is_of_the_tools]).is_empty());
}

#[test]
fn refuses_a_test_where_nothing_looks_and_says_where_to_put_it() {
    for (file, to_do) in [
        ("web/site/src/tools/a/b/c.test.ts", "src/tools/**/*.test.ts), or widen a pattern"),
        ("web/dashboard/src/app/page.test.tsx", "web/dashboard/tests/browser/*.test.ts), or widen"),
        ("web/new/src/a.test.ts", "`Suite`"),
        ("tools/walk/areas_test.sh", "tools/lib/ or tools/factory/"),
        ("tools/lib/deeper/a_test.py", "tools/lib/ or tools/factory/"),
        ("tools/lib/test_a.py", "tools/lib/ or tools/factory/"),
        ("tools/drop-rules/other_test.py", "tools/lib/ or tools/factory/"),
        ("tools/e2e/pay.test.js", "`.test.mjs`"),
        ("install/a.test.cjs", "anywhere under tools/"),
    ] {
        let found = shape(&root(), &[file.to_owned()]);
        assert_eq!(found, [refusal(file, &web())], "{file}");
        assert!(found[0].starts_with(&format!("{file}: nothing in CI runs this test")), "{found:?}");
        assert!(found[0].contains(to_do), "{found:?}");
    }
}

#[test]
fn leaves_what_is_no_test_alone() {
    let files =
        ["web/site/src/tools/a/b/c.ts", "docs/contest.md", "tools/walk/latest_test.md", "a/test_a.sh"];
    assert_eq!(shape(&root(), &files.map(str::to_owned)), Vec::<String>::new());
}
